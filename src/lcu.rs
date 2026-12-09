use anyhow::Result;
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use sysinfo::System;

use crate::models::{Hero, LcuConnection, Settings};
use crate::utils::{CHAMP_FILE, DATA_DIR, IMG_DIR, VERSION_FILE};

pub async fn lcu_request(
    client: &Client,
    conn: &LcuConnection,
    method: &str,
    endpoint: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value> {
    let url = format!("{}{}", conn.url, endpoint);
    let builder = match method {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "PATCH" => client.patch(&url),
        _ => client.get(&url),
    };
    let req = builder
        .header("Authorization", &conn.auth_header)
        .header("Accept", "application/json");
    let resp = if let Some(b) = body {
        req.json(&b).send().await?
    } else {
        req.send().await?
    };
    Ok(resp.json().await.unwrap_or(serde_json::json!({})))
}

pub fn find_lcu_process(sys: &System) -> Option<(String, String)> {
    for (_pid, process) in sys.processes() {
        if process.name().eq_ignore_ascii_case("LeagueClientUx.exe") {
            let cmd = process.cmd();
            let mut port = None;
            let mut token = None;
            for arg in cmd {
                let s = arg.to_string_lossy();
                if s.starts_with("--app-port=") {
                    port = Some(s.replace("--app-port=", ""));
                }
                if s.starts_with("--remoting-auth-token=") {
                    token = Some(s.replace("--remoting-auth-token=", ""));
                }
            }
            if let (Some(p), Some(t)) = (port, token) {
                return Some((p, t));
            }
        }
    }
    None
}

/// 解析英雄 JSON 并写入共享表，成功返回 true
fn parse_champions(content: &str, shared_heroes: &Arc<Mutex<HashMap<i32, Hero>>>) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(content) else {
        return false;
    };
    let Some(data) = v.get("data").and_then(|d| d.as_object()) else {
        return false;
    };
    let mut map = shared_heroes.lock().unwrap();
    map.clear();
    for (_, val) in data {
        let key = val
            .get("key")
            .and_then(|x| x.as_str())
            .unwrap_or("0")
            .parse::<i32>()
            .unwrap_or(0);
        let name = val
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let title = val
            .get("title")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let id_str = val
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let img = val
            .get("image")
            .and_then(|x| x.get("full"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let alias = format!("{} {} {}", name, title, id_str).to_lowercase();
        map.insert(
            key,
            Hero {
                id: key,
                name,
                title,
                alias,
                image_name: img,
            },
        );
    }
    true
}

/// 同步读取本地英雄数据（纯磁盘，毫秒级）。启动时在首帧之前调用，
/// 列表里立刻就有英雄名，不必等任何网络请求。
pub fn load_local_champions(shared_heroes: &Arc<Mutex<HashMap<i32, Hero>>>) -> bool {
    let Ok(content) = fs::read_to_string(CHAMP_FILE) else {
        return false;
    };
    parse_champions(&content, shared_heroes)
}

/// 后台刷新：只有官方版本与本地不一致时才重新下载并重载。
/// 网络不可用时直接沿用本地数据，绝不阻塞启动。返回是否更新了数据。
pub async fn refresh_champions(
    client: &Client,
    shared_heroes: &Arc<Mutex<HashMap<i32, Hero>>>,
) -> bool {
    let Ok(resp) = client
        .get("https://ddragon.leagueoflegends.com/api/versions.json")
        .send()
        .await
    else {
        return false;
    };
    let Ok(arr) = resp.json::<Vec<String>>().await else {
        return false;
    };
    let Some(version) = arr.first().cloned() else {
        return false;
    };
    let local_ver = fs::read_to_string(VERSION_FILE).unwrap_or_default();
    if version == local_ver.trim() && Path::new(CHAMP_FILE).exists() {
        return false;
    }
    let c_url = format!(
        "https://ddragon.leagueoflegends.com/cdn/{}/data/zh_CN/champion.json",
        version
    );
    let Ok(resp) = client.get(&c_url).send().await else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(txt) = resp.text().await else {
        return false;
    };
    // 先解析成功再落盘，避免残缺响应覆盖掉可用的本地数据
    if !parse_champions(&txt, shared_heroes) {
        return false;
    }
    let _ = fs::create_dir_all(DATA_DIR);
    let _ = fs::write(CHAMP_FILE, &txt);
    let _ = fs::write(VERSION_FILE, &version);
    true
}

/// 后台预取缺失头像：只下载本地没有的文件，已缓存的全部跳过（几次 stat 即可判定）。
/// 4 路并发、不重试——失败的文件仍由 UI 的按需加载兜底，不会反复打 CDN。
pub async fn prefetch_avatars(client: &Client, shared_heroes: &Arc<Mutex<HashMap<i32, Hero>>>) {
    let Some(version) = fs::read_to_string(VERSION_FILE)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    let names: Vec<String> = {
        let map = shared_heroes.lock().unwrap();
        let mut set: HashSet<String> = HashSet::new();
        for h in map.values() {
            if !h.image_name.is_empty() {
                set.insert(h.image_name.clone());
            }
        }
        set.into_iter().collect()
    };
    let missing: Vec<String> = names
        .into_iter()
        .filter(|n| !Path::new(&format!("{}/{}", IMG_DIR, n)).exists())
        .collect();
    if missing.is_empty() {
        return;
    }
    let _ = fs::create_dir_all(IMG_DIR);
    let chunk = missing.len().div_ceil(4).max(1);
    for group in missing.chunks(chunk) {
        let client = client.clone();
        let version = version.clone();
        let group = group.to_vec();
        tokio::spawn(async move {
            for name in group {
                let path = format!("{}/{}", IMG_DIR, name);
                if Path::new(&path).exists() {
                    continue;
                }
                let url = format!(
                    "https://ddragon.leagueoflegends.com/cdn/{}/img/champion/{}",
                    version, name
                );
                let Ok(resp) = client.get(&url).send().await else {
                    continue;
                };
                if !resp.status().is_success() {
                    continue;
                }
                let Ok(bytes) = resp.bytes().await else {
                    continue;
                };
                let _ = fs::write(&path, &bytes);
            }
        });
    }
}

pub async fn spoof_rank(client: &Client, conn: &LcuConnection, s: &Settings) {
    let payload = serde_json::json!({ "lol": { "rankedLeagueTier": s.spoof_tier, "rankedLeagueDivision": s.spoof_div, "rankedLeagueQueue": "RANKED_SOLO_5x5", "rankedLeagueJo": "RUBY" } });
    let _ = lcu_request(client, conn, "PUT", "/lol-chat/v1/me", Some(payload)).await;
}

/// 设置在线状态（availability）。`offline` 即对好友隐身，`chat` 恢复在线。
pub async fn set_availability(client: &Client, conn: &LcuConnection, avail: &str) -> Result<()> {
    let payload = serde_json::json!({ "availability": avail });
    lcu_request(client, conn, "PUT", "/lol-chat/v1/me", Some(payload)).await?;
    Ok(())
}

/// 一键隐身 / 恢复在线。
pub async fn set_invisible(client: &Client, conn: &LcuConnection, invisible: bool) -> Result<()> {
    set_availability(client, conn, if invisible { "offline" } else { "chat" }).await
}

/// 读取当前在线状态（availability），用于检测客户端是否把隐身重置回在线。
pub async fn get_availability(client: &Client, conn: &LcuConnection) -> Result<String> {
    let v = lcu_request(client, conn, "GET", "/lol-chat/v1/me", None).await?;
    Ok(v
        .get("availability")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string())
}
