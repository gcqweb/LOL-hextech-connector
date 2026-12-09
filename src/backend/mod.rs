mod champ_select;
mod flow;

use base64::prelude::*;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::lcu::{
    find_lcu_process, lcu_request, prefetch_avatars, refresh_champions, set_invisible, spoof_rank,
};
use crate::models::{ActionState, BackendMsg, GuiMsg, Hero, LcuConnection};
use crate::utils::{load_settings, save_settings_to_disk};

use champ_select::handle_champ_select;
use flow::{
    decline_ready_check, enforce_invisible, handle_end_of_game, handle_lobby, handle_ready_check,
};

pub async fn run_backend(
    tx: crossbeam_channel::Sender<GuiMsg>,
    rx: crossbeam_channel::Receiver<BackendMsg>,
    shared_heroes: Arc<Mutex<HashMap<i32, Hero>>>,
) {
    let mut settings = load_settings();
    let client = Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let mut connection: Option<LcuConnection> = None;

    // Logic State
    let mut last_phase = String::new();
    let mut honored = false;
    let mut played_again = false;
    let mut queue_timer: Option<Instant> = None;
    let mut last_bench_ids: Vec<i32> = Vec::new();
    // 隐身漂移复查计时：None 表示下一 tick 立即复查（连接/阶段切换后）。
    let mut invis_check: Option<Instant> = None;
    // 上一 tick 是否处于游戏中，用于只在进出游戏时切换进程优先级
    let mut was_in_game = false;

    // Action Tracking (ActionID -> State)
    let mut handled_actions: HashMap<i64, ActionState> = HashMap::new();

    // 英雄数据已在 main 中从本地 JSON 同步载入；这里只在后台检查官方版本，
    // 版本变了才重新下载，并顺带预取缺失头像。连接检测与抢人逻辑都不必等网络。
    {
        let client = client.clone();
        let heroes = shared_heroes.clone();
        let tx = tx.clone();
        tokio::spawn(async move {
            if refresh_champions(&client, &heroes).await {
                let _ = tx.send(GuiMsg::Log("英雄数据已更新".into()));
            }
            prefetch_avatars(&client, &heroes).await;
        });
    }

    loop {
        // 1. Process Messages
        while let Ok(msg) = rx.try_recv() {
            match msg {
                BackendMsg::SaveSettings(s) => {
                    settings = s;
                    save_settings_to_disk(&settings);
                }
                BackendMsg::SwapChamp(id) => {
                    if let Some(conn) = &connection {
                        let _ = lcu_request(
                            &client,
                            conn,
                            "POST",
                            &format!("/lol-champ-select/v1/session/bench/swap/{}", id),
                            None,
                        )
                        .await;
                    }
                }
                BackendMsg::UpdateRank => {
                    if let Some(conn) = &connection {
                        spoof_rank(&client, conn, &settings).await;
                    }
                }
                BackendMsg::ForceReconnect => {
                    connection = None;
                    tx.send(GuiMsg::Status(false)).unwrap();
                    tx.send(GuiMsg::Log("正在重连...".into())).unwrap();
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                BackendMsg::DeclineReadyCheck => {
                    if let Some(conn) = &connection {
                        decline_ready_check(&client, conn).await;
                        tx.send(GuiMsg::Log("已拒绝准备检查".into())).unwrap();
                        tx.send(GuiMsg::ReadyCheckState(false)).unwrap();
                    }
                }
                BackendMsg::SetInvisible(invisible) => {
                    if let Some(conn) = &connection {
                        match set_invisible(&client, conn, invisible).await {
                            Ok(_) => {
                                tx.send(GuiMsg::Log(
                                    if invisible { "已隐身，好友将看到你离线" } else { "已恢复在线" }.into(),
                                ))
                                .unwrap();
                            }
                            Err(_) => tx.send(GuiMsg::Log("隐身状态切换失败".into())).unwrap(),
                        }
                    } else {
                        tx.send(GuiMsg::Log("未连接客户端，无法切换隐身".into())).unwrap();
                    }
                }
                // BackendMsg::LaunchClient => {
                //     tx.send(GuiMsg::Log("正在启动客户端...".into())).unwrap();
                //     // 启动英雄联盟客户端
                //     let _ = std::process::Command::new("cmd")
                //         .args(&["/C", "start", "league://"])
                //         .spawn();
                // }
            }
        }

        // 2. Connection Handling
        if connection.is_none() {
            // 只枚举进程并读取命令行（端口 / token 就在命令行里）。
            // System::new_all() 会连带刷新磁盘 / 网络 / 组件 / 用户，1 秒一次纯属浪费。
            let Ok(mut sys) = System::new() else {
                tx.send(GuiMsg::Status(false)).unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            };
            sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
            );
            match find_lcu_process(&sys) {
                Some((port, token)) => {
                    let auth = format!(
                        "Basic {}",
                        BASE64_STANDARD.encode(format!("riot:{}", token))
                    );
                    connection = Some(LcuConnection {
                        url: format!("https://127.0.0.1:{}", port),
                        auth_header: auth,
                    });
                    tx.send(GuiMsg::Log("已连接客户端".into())).unwrap();
                    tx.send(GuiMsg::Status(true)).unwrap();

                    // Reset State
                    last_phase = "None".into();
                    handled_actions.clear();

                    if settings.spoof_rank {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        spoof_rank(&client, connection.as_ref().unwrap(), &settings).await;
                    }

                    // 连接后按用户设置应用隐身（不受暂停接管影响）。
                    if settings.invisible {
                        let conn = connection.as_ref().unwrap();
                        if set_invisible(&client, conn, true).await.is_ok() {
                            tx.send(GuiMsg::Log("已隐身（好友看到离线）".into())).unwrap();
                        }
                    }
                }
                None => {
                    tx.send(GuiMsg::Status(false)).unwrap();
                    tokio::time::sleep(Duration::from_secs(1)).await; // Retry every 1s
                    continue;
                }
            }
        }

        let conn = connection.as_ref().unwrap().clone();

        // 3. Gameflow Phase
        let phase_val = match lcu_request(
            &client,
            &conn,
            "GET",
            "/lol-gameflow/v1/gameflow-phase",
            None,
        )
        .await
        {
            Ok(v) => v,
            Err(_) => {
                tx.send(GuiMsg::Log("连接断开".into())).unwrap();
                tx.send(GuiMsg::Status(false)).unwrap();
                connection = None;
                continue;
            }
        };

        let phase = phase_val.as_str().unwrap_or("None").to_string();
        if phase != last_phase {
            last_phase = phase.clone();
            // 阶段切换（尤其回大厅/重建房间）是客户端重置在线状态的高发点，立即复查隐身
            invis_check = None;
            tx.send(GuiMsg::Log(format!("状态: {}", phase))).unwrap();
            
            // 发送阶段更新到 GUI
            tx.send(GuiMsg::PhaseUpdate(phase.clone())).unwrap();
            
            // 如果离开 ReadyCheck 阶段，确保重置准备检查状态
            if phase != "ReadyCheck" {
                let _ = tx.send(GuiMsg::ReadyCheckState(false));
            }

            // Phase Change Reset - 进入新的 ChampSelect 时清除旧状态
            if phase == "ChampSelect" {
                handled_actions.clear();
            }
            if phase == "Lobby" {
                honored = false;
                played_again = false;
                queue_timer = None;
                if settings.spoof_rank {
                    spoof_rank(&client, &conn, &settings).await;
                }
            }
        }

        // 4. Phase Specific Logic
        let mut loop_delay = Duration::from_secs(2);
        // 游戏中没有任何需要抢时间的动作：拉长轮询间隔、降低隐身复查频率，
        // 并把自身进程优先级降到"低于正常"，把 CPU / 内存带宽让给游戏本体。
        let in_game = matches!(phase.as_str(), "InProgress" | "GameStart");
        if in_game != was_in_game {
            was_in_game = in_game;
            crate::utils::set_low_priority(in_game);
        }

        match phase.as_str() {
            "ReadyCheck" => {
                loop_delay = Duration::from_millis(500);
                handle_ready_check(&client, &conn, &settings, &tx).await;
            }
            "ChampSelect" => {
                loop_delay = Duration::from_millis(200); // Fast tick for locking
                handle_champ_select(
                    &client,
                    &conn,
                    &settings,
                    &tx,
                    &mut last_bench_ids,
                    &mut handled_actions,
                    &shared_heroes,
                )
                .await;
            }
            "PreEndOfGame" | "EndOfGame" | "WaitingForStats" => {
                handle_end_of_game(
                    &client,
                    &conn,
                    &settings,
                    &tx,
                    &mut honored,
                    &mut played_again,
                )
                .await;
            }
            "Lobby" => {
                handle_lobby(&client, &conn, &settings, &tx, &mut queue_timer).await;
            }
            "InProgress" | "GameStart" => {
                loop_delay = Duration::from_secs(10);
            }
            _ => {}
        }

        // 隐身持续生效：客户端会在回大厅 / 重建房间 / 聊天重连时把 availability
        // 重置为 chat，导致游戏结束后"掉隐身"。周期检测漂移并重新置 offline；
        // 阶段切换后 invis_check=None 会立即复查。不受暂停接管影响。
        // 游戏中客户端不会重置在线状态，30 秒复查一次即可。
        let invis_interval = if in_game {
            Duration::from_secs(30)
        } else {
            Duration::from_secs(3)
        };
        if settings.invisible && invis_check.map_or(true, |t| t.elapsed() >= invis_interval) {
            invis_check = Some(Instant::now());
            enforce_invisible(&client, &conn, &tx).await;
        }

        tokio::time::sleep(loop_delay).await;
    }
}
