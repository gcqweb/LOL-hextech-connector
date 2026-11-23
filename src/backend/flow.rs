use reqwest::Client;
use std::time::{Duration, Instant};

use crate::lcu::{get_availability, lcu_request, set_invisible};
use crate::models::{GuiMsg, LcuConnection, Settings};

pub async fn handle_ready_check(
    client: &Client,
    conn: &LcuConnection,
    settings: &Settings,
    tx: &crossbeam_channel::Sender<GuiMsg>,
) {
    // 检查准备检查状态
    if let Ok(ready_check) = lcu_request(
        client,
        conn,
        "GET",
        "/lol-matchmaking/v1/ready-check",
        None,
    )
    .await
    {
        // 获取状态字段
        let state = ready_check.get("state").and_then(|s| s.as_str()).unwrap_or("");
        
        // 如果状态是 InProgress，通知 GUI 显示准备检查状态
        if state == "InProgress" {
            tx.send(GuiMsg::ReadyCheckState(true)).unwrap();
            
            // 如果启用自动接受（暂停接管时不自动接受，但仍上报状态供手动取消）
            if settings.auto_accept && !settings.pause_all {
                let _ = lcu_request(
                    client,
                    conn,
                    "POST",
                    "/lol-matchmaking/v1/ready-check/accept",
                    None,
                )
                .await;
            }
        } else {
            // 准备检查结束，通知 GUI
            tx.send(GuiMsg::ReadyCheckState(false)).unwrap();
        }
    } else {
        // 请求失败，通知 GUI 准备检查已结束
        tx.send(GuiMsg::ReadyCheckState(false)).unwrap();
    }
}

/// 拒绝准备检查
pub async fn decline_ready_check(
    client: &Client,
    conn: &LcuConnection,
) {
    let _ = lcu_request(
        client,
        conn,
        "POST",
        "/lol-matchmaking/v1/ready-check/decline",
        None,
    )
    .await;
}

pub async fn handle_end_of_game(
    client: &Client,
    conn: &LcuConnection,
    settings: &Settings,
    tx: &crossbeam_channel::Sender<GuiMsg>,
    honored: &mut bool,
    played_again: &mut bool,
) {
    if settings.pause_all {
        return;
    }
    if settings.auto_honor && !*honored {
        if let Ok(ballot) =
            lcu_request(client, conn, "GET", "/lol-honor-v2/v1/ballot", None).await
        {
            if let Some(gid) = ballot.get("gameId") {
                let _ = lcu_request(
                    client,
                    conn,
                    "POST",
                    "/lol-honor-v2/v1/honor-player",
                    Some(serde_json::json!({"gameId": gid, "honorCategory": "OPT_OUT"})),
                )
                .await;
                *honored = true;
                tx.send(GuiMsg::Log("跳过点赞".into())).unwrap();
            }
        }
    }
    if settings.play_again && !*played_again {
        let _ = lcu_request(client, conn, "POST", "/lol-lobby/v2/play-again", None).await;
        *played_again = true;
        tx.send(GuiMsg::Log("返回房间".into())).unwrap();
    }
}

pub async fn handle_lobby(
    client: &Client,
    conn: &LcuConnection,
    settings: &Settings,
    tx: &crossbeam_channel::Sender<GuiMsg>,
    queue_timer: &mut Option<Instant>,
) {
    if settings.pause_all {
        return;
    }
    if settings.auto_queue {
        if queue_timer.is_none() {
            *queue_timer = Some(Instant::now());
            tx.send(GuiMsg::Log(format!("{}s后匹配", settings.queue_delay)))
                .unwrap();
        }
        if let Some(t) = queue_timer {
            if t.elapsed().as_secs() >= settings.queue_delay {
                if let Ok(st) = lcu_request(
                    client,
                    conn,
                    "GET",
                    "/lol-lobby/v2/lobby/matchmaking/search-state",
                    None,
                )
                .await
                {
                    if st.get("searchState").and_then(|s| s.as_str()).unwrap_or("") != "Searching" {
                        let _ = lcu_request(
                            client,
                            conn,
                            "POST",
                            "/lol-lobby/v2/lobby/matchmaking/search",
                            None,
                        )
                        .await;
                        tx.send(GuiMsg::Log("开始匹配".into())).unwrap();
                    }
                }
                *queue_timer = Some(Instant::now() + Duration::from_secs(9999));
            }
        }
    }
}

/// 隐身漂移修复：客户端会在回大厅 / 重建房间 / 聊天重连时把 availability 重置为
/// chat（表现为游戏结束后"掉隐身"、好友看到在线+创建房间）。检测到非 offline 时
/// 重新下发隐身。返回是否重新下发。
pub async fn enforce_invisible(
    client: &Client,
    conn: &LcuConnection,
    tx: &crossbeam_channel::Sender<GuiMsg>,
) -> bool {
    if let Ok(avail) = get_availability(client, conn).await {
        if avail != "offline" && set_invisible(client, conn, true).await.is_ok() {
            let _ = tx.send(GuiMsg::Log("客户端重置了在线状态，已重新隐身".into()));
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 暂停接管时 lobby / end_of_game 自动化应早退：不产生消息、不触发网络、不改动状态。
    #[test]
    fn pause_all_skips_lobby_and_end_of_game() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = Client::new();
        let conn = LcuConnection {
            url: "https://127.0.0.1:1".into(),
            auth_header: "Basic eA==".into(),
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut s = Settings::default();
        s.pause_all = true;
        s.auto_queue = true;
        s.auto_honor = true;
        s.play_again = true;
        let mut queue_timer = None;
        let mut honored = false;
        let mut played_again = false;
        rt.block_on(async {
            handle_lobby(&client, &conn, &s, &tx, &mut queue_timer).await;
            handle_end_of_game(&client, &conn, &s, &tx, &mut honored, &mut played_again).await;
        });
        assert!(rx.try_recv().is_err(), "暂停时不应产生任何自动化消息");
        assert!(queue_timer.is_none(), "暂停时不应启动匹配计时");
        assert!(!honored && !played_again, "暂停时不应执行点赞 / 回房间");
    }

    /// 极简 LCU _chat 模拟：GET 返回当前 availability，PUT 记录并置 offline。
    struct MockChat {
        availability: String,
        puts: usize,
    }

    async fn spawn_mock_chat(state: std::sync::Arc<std::sync::Mutex<MockChat>>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = match listener.accept().await {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let state = state.clone();
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 1024];
                    let header_end = loop {
                        let n = match sock.read(&mut tmp).await {
                            Ok(n) => n,
                            Err(_) => return,
                        };
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos + 4;
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let mut lines = head.lines();
                    let req_line = lines.next().unwrap_or("").to_string();
                    let mut parts = req_line.split_whitespace();
                    let method = parts.next().unwrap_or("").to_string();
                    let path = parts.next().unwrap_or("").to_string();
                    let content_length: usize = lines
                        .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
                        .and_then(|l| l.split(':').nth(1))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    while buf.len() < header_end + content_length {
                        let n = match sock.read(&mut tmp).await {
                            Ok(n) => n,
                            Err(_) => return,
                        };
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let (status, body) = {
                        let mut s = state.lock().unwrap();
                        if method == "GET" && path == "/lol-chat/v1/me" {
                            (
                                "200 OK",
                                format!("{{\"availability\":\"{}\"}}", s.availability),
                            )
                        } else if method == "PUT" && path == "/lol-chat/v1/me" {
                            s.puts += 1;
                            s.availability = "offline".into();
                            ("200 OK", "{}".to_string())
                        } else {
                            ("404 Not Found", "{}".to_string())
                        }
                    };
                    let resp = format!(
                        "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        status,
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        format!("http://{}", addr)
    }

    /// 回归：客户端把 availability 重置为 chat（游戏结束回大厅）后，
    /// enforce_invisible 应重新下发隐身；已 offline 时不重复下发。
    #[test]
    fn enforce_invisible_reapplies_after_client_reset() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let state = std::sync::Arc::new(std::sync::Mutex::new(MockChat {
            availability: "chat".into(),
            puts: 0,
        }));
        let (tx, rx) = crossbeam_channel::unbounded();
        let client = Client::new();
        rt.block_on(async {
            let url = spawn_mock_chat(state.clone()).await;
            let conn = LcuConnection {
                url,
                auth_header: "Basic eA==".into(),
            };
            assert!(
                enforce_invisible(&client, &conn, &tx).await,
                "被重置为 chat 时应重新隐身"
            );
            assert_eq!(state.lock().unwrap().puts, 1, "应下发一次 PUT offline");
            assert_eq!(state.lock().unwrap().availability, "offline");
            assert!(
                !enforce_invisible(&client, &conn, &tx).await,
                "已 offline 不应重复下发"
            );
            assert_eq!(state.lock().unwrap().puts, 1);
        });
        let logged = rx
            .try_iter()
            .any(|m| matches!(m, GuiMsg::Log(s) if s.contains("重新隐身")));
        assert!(logged, "重新隐身应写日志");
    }
}
