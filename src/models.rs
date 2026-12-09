use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// --- Constants ---
pub const TIER_MAP: [(&str, &str); 9] = [
    ("IRON", "坚韧黑铁"),
    ("BRONZE", "英勇黄铜"),
    ("SILVER", "不屈白银"),
    ("GOLD", "荣耀黄金"),
    ("PLATINUM", "华贵铂金"),
    ("EMERALD", "流光翡翠"),
    ("DIAMOND", "璀璨钻石"),
    ("MASTER", "超凡大师"),
    ("CHALLENGER", "最强王者"),
];

// --- Data Structures ---
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    pub auto_accept: bool,
    pub auto_honor: bool,
    pub play_again: bool,
    pub auto_queue: bool,
    pub queue_delay: u64,
    pub spoof_rank: bool,
    pub spoof_tier: String,
    pub spoof_div: String,
    pub aram_snipe: bool,
    pub snipe_list: Vec<i32>,
    pub sr_enable: bool,
    pub sr_ban_enable: bool,
    pub auto_lock: bool,
    pub auto_ban_lock: bool,
    pub lock_time: u64,
    pub ban_time: u64,
    pub sr_picks: HashMap<String, i32>,
    pub sr_bans: HashMap<String, i32>,
    /// 隐身挂机：启用后好友列表显示你离线（availability=offline），关闭恢复在线
    #[serde(default)]
    pub invisible: bool,
    /// 暂停接管：启用后所有自动化失效（各开关的已保存值保留，关闭即恢复）
    #[serde(default)]
    pub pause_all: bool,
    /// 显示日志面板（默认关闭，作为用户工具日志非必需）
    #[serde(default)]
    pub show_log: bool,
    /// 窗口位置持久化（全局坐标）；启动时恢复，越界则夹回最近边缘并留边距
    #[serde(default)]
    pub window_pos: Option<[f32; 2]>,
    /// 极简微缩模式：双击顶部标题栏切换，仅保留 4 个高频硬开关与条件板凳席
    #[serde(default)]
    pub micro_mode: bool,
    /// 窗口置顶：非游戏阶段保持在最前；进入游戏自动让位，避免遮挡全屏对局
    #[serde(default)]
    pub always_on_top: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_accept: true,
            auto_honor: true,
            play_again: true,
            auto_queue: false,
            queue_delay: 3,
            spoof_rank: false,
            spoof_tier: "CHALLENGER".to_string(),
            spoof_div: "I".to_string(),
            aram_snipe: true,
            snipe_list: vec![],
            sr_enable: true,
            sr_ban_enable: true,
            auto_lock: false,
            auto_ban_lock: true,
            lock_time: 3,
            ban_time: 2,
            sr_picks: HashMap::new(),
            sr_bans: HashMap::new(),
            invisible: false,
            pause_all: false,
            show_log: false,
            window_pos: None,
            micro_mode: false,
            always_on_top: false,
        }
    }
}

#[derive(Clone)]
pub struct LcuConnection {
    pub url: String,
    pub auth_header: String,
}

pub enum GuiMsg {
    Log(String),
    Status(bool),
    BenchUpdate(Vec<i32>),
    /// 准备检查状态 (是否在准备检查中)
    ReadyCheckState(bool),
    /// 游戏阶段更新
    PhaseUpdate(String),
    /// 是否大乱斗（benchEnabled）；微缩模式据此决定板凳席显隐
    AramMode(bool),
}

pub enum BackendMsg {
    SwapChamp(i32),
    SaveSettings(Settings),
    UpdateRank,
    ForceReconnect,
    /// 拒绝准备检查
    DeclineReadyCheck,
    /// 隐身切换（true=offline，false=恢复在线）
    SetInvisible(bool),
}

#[derive(Clone, Debug)]
pub struct Hero {
    pub id: i32,
    pub name: String,
    pub title: String,
    pub alias: String,
    pub image_name: String,
}

// --- Action State ---
#[derive(Clone, Default)]
pub struct ActionState {
    pub hovered: bool,
    pub completed: bool,
    pub last_act_time: Option<std::time::Instant>,
    /// 计划执行锁定的时间点（当 isInProgress 首次为 true 时设置）
    pub lock_scheduled_at: Option<std::time::Instant>,
}
