use chrono::Local;
use eframe::{egui, App};
use egui::{Color32, FontData, FontDefinitions, FontFamily, Vec2};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::models::{BackendMsg, GuiMsg, Hero, Settings, TIER_MAP};
use crate::utils::{load_settings, IMG_DIR, VERSION_FILE};
mod aram;
mod micro;
mod normal;
mod sr;
mod widgets;
mod window;

pub use widgets::*;
pub use window::clamp_to_screen;

#[cfg(test)]
mod tests;


pub struct HexApp {
    log_lines: Vec<String>,
    connected: bool,
    status_text: String,
    tx_to_backend: crossbeam_channel::Sender<BackendMsg>,
    rx_from_backend: crossbeam_channel::Receiver<GuiMsg>,
    settings: Settings,
    heroes: Arc<Mutex<HashMap<i32, Hero>>>,
    bench_ids: Vec<i32>,
    /// 当前是否大乱斗（后端 benchEnabled）；微缩模式据此显隐板凳席
    is_aram: bool,
    search_input: String,
    search_result: Vec<Hero>,
    /// 抢人搜索下拉是否展开
    snipe_open: bool,
    /// 下拉列表中键盘高亮的行
    snipe_highlight: usize,
    /// 是否已用 ↑↓ 键做过键盘导航；未导航时不画高亮背景，
    /// 否则首行会被误认为当前选中项
    snipe_key_nav: bool,
    /// 单例英雄选择浮窗目标：(位置 key, 是否禁用列)
    sr_picker: Option<(String, bool)>,
    picker_query: String,
    picker_results: Vec<Hero>,
    picker_highlight: usize,
    /// 同 snipe_key_nav：浮窗未做键盘导航时不画高亮背景
    picker_key_nav: bool,
    picker_anchor: egui::Rect,
    /// 上次发送的自适应窗口高度，避免重复下发命令
    last_window_h: f32,
    /// 上次发送的自适应窗口宽度，避免重复下发命令
    last_window_w: f32,
    /// 统一卡片内容宽度：所有卡片对齐到最宽卡片，只增不减以收敛
    content_w: f32,
    /// 上次记录的窗口位置，用于检测移动并持久化
    last_window_pos: Option<egui::Pos2>,
    /// 是否已在启动时恢复过窗口位置
    restored_pos: bool,
    /// 启动恢复位置剩余下发帧数（幂等重复，确保命令生效）
    restore_frames: u8,
    /// 窗口位置最近一次变化的时刻；稳定 300ms 后防抖写盘
    pos_dirty_since: Option<std::time::Instant>,
    /// 手动拖拽抓取点（指针相对窗口左上角的偏移）；None 表示未拖拽
    drag_offset: Option<egui::Vec2>,
    /// 拖拽期间自己上次下发的窗口左上角（整像素）。outer_rect 比实际位置滞后一帧，
    /// 且系统落位为整像素，二者都不能作换算基准，否则不跟手 / 静止时像素级来回抖。
    drag_base: Option<egui::Pos2>,
    /// 上次换算所用的指针本地坐标；egui 本地坐标不随窗口移动重基，
    /// 无新指针事件的帧重复换算会把自身位移再计一次（原地横跳），据此跳过。
    drag_last_lp: Option<egui::Pos2>,
    image_cache: HashMap<String, egui::TextureHandle>,
    /// 头像懒加载：UI 线程只查缓存，缺失时把任务丢给后台线程
    image_job_tx: crossbeam_channel::Sender<String>,
    image_job_rx: Option<crossbeam_channel::Receiver<String>>,
    image_evt_tx: Option<crossbeam_channel::Sender<ImageEvent>>,
    image_evt_rx: crossbeam_channel::Receiver<ImageEvent>,
    /// 已入队（下载/解码中）的头像名
    image_requested: HashSet<String>,
    /// 加载失败的头像名及失败时刻，60 秒后才允许重试
    image_failed: HashMap<String, Instant>,
    /// 是否在准备检查中
    in_ready_check: bool,
    /// 当前游戏阶段
    current_phase: String,
    /// 已下发过的窗口层级；避免每帧重复发送同一条命令
    applied_window_level: Option<egui::WindowLevel>,
    /// 系统边框/圆角只需在首帧关一次
    borderless_applied: bool,
}

/// 后台头像线程回传的事件
enum ImageEvent {
    Loaded(String, egui::ColorImage),
    Failed(String),
}

/// 后台头像线程数：4 个足够在几秒内铺满列表，又不至于占满带宽
const IMAGE_WORKERS: usize = 4;
/// 头像加载失败后的重试间隔
const IMAGE_RETRY: Duration = Duration::from_secs(60);
impl HexApp {
    pub fn new(
        ctx: &egui::Context,
        tx: crossbeam_channel::Sender<BackendMsg>,
        rx: crossbeam_channel::Receiver<GuiMsg>,
        heroes: Arc<Mutex<HashMap<i32, Hero>>>,
    ) -> Self {
        let mut fonts = FontDefinitions::default();
        let font_name = "sys_font".to_owned();
        let mut loaded = false;
        if let Ok(data) = fs::read("C:\\Windows\\Fonts\\msyh.ttc") {
            fonts
                .font_data
                .insert(font_name.clone(), Arc::new(FontData::from_owned(data)));
            loaded = true;
        } else if let Ok(data) = fs::read("C:\\Windows\\Fonts\\simhei.ttf") {
            fonts
                .font_data
                .insert(font_name.clone(), Arc::new(FontData::from_owned(data)));
            loaded = true;
        }
        if loaded {
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, font_name.clone());
            fonts
                .families
                .get_mut(&FontFamily::Monospace)
                .unwrap()
                .insert(0, font_name);
            ctx.set_fonts(fonts);
        }
        ctx.set_theme(egui::Theme::Dark);
        configure_visuals(ctx);
        let settings = load_settings();
        let (image_job_tx, image_job_rx) = crossbeam_channel::unbounded();
        let (image_evt_tx, image_evt_rx) = crossbeam_channel::unbounded();
        Self {
            log_lines: vec!["初始化...".into()],
            connected: false,
            status_text: "未连接".into(),
            tx_to_backend: tx,
            rx_from_backend: rx,
            settings,
            heroes,
            bench_ids: vec![],
            is_aram: false,
            search_input: String::new(),
            search_result: vec![],
            snipe_open: false,
            snipe_highlight: 0,
            snipe_key_nav: false,
            sr_picker: None,
            picker_query: String::new(),
            picker_results: vec![],
            picker_highlight: 0,
            picker_key_nav: false,
            picker_anchor: egui::Rect::NOTHING,
            last_window_h: 0.0,
            last_window_w: 0.0,
            content_w: 300.0,
            last_window_pos: None,
            restored_pos: false,
            restore_frames: 0,
            pos_dirty_since: None,
            drag_offset: None,
            drag_base: None,
            drag_last_lp: None,
            image_cache: HashMap::new(),
            image_job_tx,
            image_job_rx: Some(image_job_rx),
            image_evt_tx: Some(image_evt_tx),
            image_evt_rx,
            image_requested: HashSet::new(),
            image_failed: HashMap::new(),
            in_ready_check: false,
            current_phase: String::new(),
            applied_window_level: None,
            borderless_applied: false,
        }
    }

    fn trigger_save(&self) {
        let _ = self
            .tx_to_backend
            .send(BackendMsg::SaveSettings(self.settings.clone()));
    }

    /// 英雄数据是否尚未载入（本地 JSON 缺失且后台下载未完成）。
    /// 仅在这种情况下列表显示"加载中"，正常启动时首帧就有数据，不会出现。
    pub(super) fn heroes_loading(&self) -> bool {
        self.heroes.lock().map(|m| m.is_empty()).unwrap_or(false)
    }

    /// 根据当前阶段更新状态文本
    fn update_status_from_phase(&mut self) {
        self.status_text = match self.current_phase.as_str() {
            "Lobby" => "● 房间中".into(),
            "Matchmaking" => "● 匹配中".into(),
            "ReadyCheck" => "准备检查中".into(),
            "ChampSelect" => "● 选人中".into(),
            "InProgress" | "GameStart" => "● 游戏中".into(),
            "WaitingForStats" | "PreEndOfGame" | "EndOfGame" => "● 结算中".into(),
            _ => "● 已连接".into(),
        };
    }

    /// 取头像贴图：只查缓存。未命中时把任务交给后台线程并返回 None，
    /// 由调用方绘制占位，避免下载/解码阻塞 UI 线程（滚动与输入会卡顿）。
    fn get_image(&mut self, ctx: &egui::Context, image_name: &str) -> Option<egui::TextureHandle> {
        if let Some(handle) = self.image_cache.get(image_name) {
            return Some(handle.clone());
        }
        self.request_image(ctx, image_name);
        None
    }

    fn request_image(&mut self, ctx: &egui::Context, image_name: &str) {
        if self.image_requested.contains(image_name) {
            return;
        }
        if let Some(t) = self.image_failed.get(image_name) {
            if t.elapsed() < IMAGE_RETRY {
                return;
            }
            self.image_failed.remove(image_name);
        }
        self.spawn_image_workers(ctx);
        self.image_requested.insert(image_name.to_string());
        let _ = self.image_job_tx.send(image_name.to_string());
    }

    /// 首次请求时才拉起后台线程；测试与离线场景不产生任何线程
    fn spawn_image_workers(&mut self, ctx: &egui::Context) {
        let (Some(job_rx), Some(evt_tx)) = (self.image_job_rx.take(), self.image_evt_tx.take())
        else {
            return;
        };
        for _ in 0..IMAGE_WORKERS {
            let job_rx = job_rx.clone();
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || image_worker(ctx, job_rx, evt_tx));
        }
    }

    /// 把后台线程解码好的头像转成贴图
    fn drain_image_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.image_evt_rx.try_recv() {
            match ev {
                ImageEvent::Loaded(name, image) => {
                    let handle = ctx.load_texture(&name, image, Default::default());
                    self.image_cache.insert(name, handle);
                }
                ImageEvent::Failed(name) => {
                    self.image_requested.remove(&name);
                    self.image_failed.insert(name, Instant::now());
                }
            }
        }
    }

    fn update_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.sync_window_position(&ctx);
        self.drain_image_events(&ctx);
        while let Ok(msg) = self.rx_from_backend.try_recv() {
            match msg {
                GuiMsg::Log(s) => {
                    self.log_lines
                        .push(format!("[{}] {}", Local::now().format("%H:%M:%S"), s));
                    if self.log_lines.len() > 50 {
                        self.log_lines.remove(0);
                    }
                }
                GuiMsg::Status(c) => {
                    self.connected = c;
                    if !c {
                        self.status_text = "未连接".into();
                        self.current_phase = String::new();
                        self.in_ready_check = false;
                        self.is_aram = false;
                    }
                }
                GuiMsg::BenchUpdate(ids) => self.bench_ids = ids,
                GuiMsg::AramMode(b) => self.is_aram = b,
                GuiMsg::ReadyCheckState(in_check) => {
                    self.in_ready_check = in_check;
                    if in_check {
                        self.status_text = "准备检查中".into();
                    } else if self.connected {
                        self.update_status_from_phase();
                    }
                }
                GuiMsg::PhaseUpdate(phase) => {
                    if phase != "ChampSelect" {
                        self.is_aram = false;
                    }
                    self.current_phase = phase;
                    if self.connected && !self.in_ready_check {
                        self.update_status_from_phase();
                    }
                }
            }
        }

        // Custom Window Frame: Deep Blue Fill, Gold Border, 8px Rounding
        let outer_margin = 6.0;

        if !self.borderless_applied {
            self.borderless_applied = true;
            crate::utils::apply_borderless_frame(crate::utils::APP_TITLE);
        }

        // 置顶：进入对局自动让位，避免压在全屏游戏上；离开对局后恢复用户设置
        let in_game = matches!(self.current_phase.as_str(), "InProgress" | "GameStart");
        let level = if self.settings.always_on_top && !in_game {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        if self.applied_window_level != Some(level) {
            self.applied_window_level = Some(level);
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }

        // 0.38 的 Frame 把描边宽度也算进内容内缩（0.29 不算），这里预先扣掉，
        // 否则内容起点比旧版多缩 1px，窗口宽高与卡片对齐全部跟着偏。
        let panel_stroke = ctx.global_style().visuals.window_stroke;
        let panel_frame = egui::Frame::window(&ctx.global_style())
            .fill(Color32::from_rgb(1, 10, 19)) // Deep Blue
            .stroke(panel_stroke)
            .inner_margin(outer_margin - panel_stroke.width)
            .corner_radius(egui::CornerRadius::same(0));

        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ui, |ui| {
                let app_rect = ui.max_rect();
                let title_bar_height = 32.0;
                let title_bar_rect = egui::Rect::from_min_size(
                    app_rect.min,
                    egui::vec2(app_rect.width(), title_bar_height),
                );
                let content_rect = egui::Rect::from_min_max(
                    egui::Pos2::new(app_rect.min.x, app_rect.min.y + title_bar_height),
                    app_rect.max,
                );


                // Title Bar Background & Drag
                let painter = ui.painter();
                let title_bg = Color32::from_rgb(4, 10, 20);
                painter.rect_filled(title_bar_rect, corner(4), title_bg);

                let title_bar_response = ui.interact(
                    title_bar_rect,
                    egui::Id::unique("title_bar"),
                    egui::Sense::click_and_drag(),
                );
                // 手动拖拽：不进入 Windows 原生模态循环（屏蔽边缘分屏）。
                // 基准用自己上次下发的整像素位置：outer_rect 滞后一帧会少移一个上帧位移
                // （不跟手），浮点基准与系统整像素落位的小数差会反馈成静止时的像素级抖动。
                // 下发整像素命令保证基准与实际落位严格一致，小数增量累积超过半像素才移动。
                let pointer_down = ctx.input(|i| i.pointer.any_down());
                if title_bar_response.drag_started() {
                    if let (Some(lp), Some(outer)) = (
                        ctx.input(|i| i.pointer.latest_pos()),
                        ctx.input(|i| i.viewport().outer_rect),
                    ) {
                        self.drag_offset = Some(lp.to_vec2());
                        self.drag_base = Some(outer.min.round());
                        self.drag_last_lp = Some(lp);
                    }
                }
                if let Some(off) = self.drag_offset {
                    if !pointer_down {
                        self.drag_offset = None;
                        self.drag_base = None;
                        self.drag_last_lp = None;
                    } else if let (Some(base), Some(lp)) =
                        (self.drag_base, ctx.input(|i| i.pointer.latest_pos()))
                    {
                        // 只在有新指针事件的帧换算：本地坐标不随窗口移动重基，
                        // 静止帧重复换算会把自身位移逐帧累加（ runaway 横跳）。
                        if self.drag_last_lp != Some(lp) {
                            self.drag_last_lp = Some(lp);
                            let desired = base + lp.to_vec2() - off;
                            // 1px 死区：过滤静止时高回报率鼠标的微抖，避免像素级来回摆
                            if (desired.x - base.x).abs() > 1.0
                                || (desired.y - base.y).abs() > 1.0
                            {
                                let target = desired.round();
                                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                                    target,
                                ));
                                self.drag_base = Some(target);
                                self.last_window_pos = Some(target);
                                self.settings.window_pos = Some([target.x, target.y]);
                                self.pos_dirty_since = Some(std::time::Instant::now());
                            }
                        }
                        ctx.request_repaint();
                        ctx.request_repaint_after(Duration::from_millis(300));
                    }
                }
                // 双击标题栏切换极简微缩模式（本地持久化）
                if title_bar_response.double_clicked() {
                    self.settings.micro_mode = !self.settings.micro_mode;
                    self.trigger_save();
                }
                // Title Bar Content
                ui.scope_builder(egui::UiBuilder::new().max_rect(title_bar_rect), |ui| {
                    if self.settings.micro_mode {
                        self.render_micro_title(ui, &ctx, title_bar_rect);
                        return;
                    }
                    self.render_normal_title(ui, &ctx, title_bar_rect);
                });

                // Main Content
                let content_size = ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                    ui.add_space(4.0);
                    if self.settings.micro_mode {
                        return self.render_micro_content(ui, &ctx);
                    }

                    self.render_normal_content(ui, &ctx)
                })
                .inner;

                // 卡片统一宽度：向最宽卡片对齐。content_size.x 为最宽卡片外框，
                // 减去卡片内边距即所需内容宽；只增不减，保证收敛不抖动。
                let needed_w = content_size.x - 12.0;
                if needed_w > self.content_w {
                    self.content_w = needed_w;
                }

                // 四、窗口尺寸自适应内容。高度 = 标题栏 + 内容(含顶距) + 上下外边距；
                // 宽度 = 内容自然宽 + 左右外边距。外边距必须计入，否则窗口比内容矮/窄
                // 几个像素就会溢出。无 ScrollArea，故不会出现滚动条。
                // 上限用显示器尺寸（稳定），不能用 screen_rect——后者等于窗口自身尺寸，
                // 以其做 clamp 会每帧把窗口缩小一点，最终塌缩成一团。
                let monitor = ctx.input(|i| i.viewport().monitor_size);
                let monitor_h = monitor.map(|s| s.y).unwrap_or(10_000.0);
                let monitor_w = monitor.map(|s| s.x).unwrap_or(10_000.0);
                // 微缩模式内容极短，下限必须放低，否则板凳席隐藏时窗口仍占一大块空白
                let (min_h, min_w) = if self.settings.micro_mode {
                    (60.0, 120.0)
                } else {
                    (220.0, 240.0)
                };
                let target_h = (title_bar_height + content_size.y + 2.0 * outer_margin)
                    .min(monitor_h - 60.0)
                    .max(min_h);
                let target_w = (content_size.x + 2.0 * outer_margin)
                    .min(monitor_w - 60.0)
                    .max(min_w);
                if (target_h - self.last_window_h).abs() > 0.5
                    || (target_w - self.last_window_w).abs() > 0.5
                {
                    self.last_window_h = target_h;
                    self.last_window_w = target_w;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        target_w, target_h,
                    )));
                    // 尺寸变化（微缩↔完整切换）后按新尺寸重新夹回屏幕：
                    // 小窗贴边时恢复大窗，若不夹回则右侧/下侧会越界。
                    if let Some(p) = self.last_window_pos {
                        let mon = monitor.unwrap_or(egui::vec2(1920.0, 1080.0));
                        let cx = clamp_to_screen(p.x, target_w, mon.x, 24.0);
                        let cy = clamp_to_screen(p.y, target_h, mon.y, 24.0);
                        if (cx - p.x).abs() > 0.5 || (cy - p.y).abs() > 0.5 {
                            let np = egui::pos2(cx, cy);
                            self.last_window_pos = Some(np);
                            self.settings.window_pos = Some([cx, cy]);
                            self.restore_frames = 3;
                            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(np));
                            self.trigger_save();
                        }
                    }
                }
            });

        self.show_sr_picker(&ctx);

        // 游戏中没有需要实时刷新的内容，把重绘间隔拉到 10s 以降低 GPU/CPU 占用
        ctx.request_repaint_after(if in_game {
            Duration::from_secs(10)
        } else {
            Duration::from_secs(2)
        });
    }
}

/// 后台头像线程：下载（缺文件时）+ 解码，全部离开 UI 线程
fn image_worker(
    ctx: egui::Context,
    job_rx: crossbeam_channel::Receiver<String>,
    evt_tx: crossbeam_channel::Sender<ImageEvent>,
) {
    // 阻塞客户端必须在普通线程里构建，在异步运行时上下文里会 panic
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .ok();
    while let Ok(name) = job_rx.recv() {
        let event = load_avatar(&name, client.as_ref());
        let loaded = matches!(event, ImageEvent::Loaded(..));
        if evt_tx.send(event).is_err() {
            break;
        }
        if loaded {
            ctx.request_repaint();
        }
    }
}

fn load_avatar(name: &str, client: Option<&reqwest::blocking::Client>) -> ImageEvent {
    let path = format!("{}/{}", IMG_DIR, name);
    if !Path::new(&path).exists() {
        let Some(client) = client else {
            return ImageEvent::Failed(name.to_string());
        };
        // 头像 CDN 版本必须与英雄数据版本一致：写死旧版本会让新英雄 404
        let Some(version) = ddragon_version(client) else {
            return ImageEvent::Failed(name.to_string());
        };
        let url = format!(
            "https://ddragon.leagueoflegends.com/cdn/{}/img/champion/{}",
            version, name
        );
        let Ok(resp) = client.get(url).send() else {
            return ImageEvent::Failed(name.to_string());
        };
        if !resp.status().is_success() {
            return ImageEvent::Failed(name.to_string());
        }
        let Ok(bytes) = resp.bytes() else {
            return ImageEvent::Failed(name.to_string());
        };
        let _ = fs::create_dir_all(IMG_DIR);
        if fs::write(&path, &bytes).is_err() {
            return ImageEvent::Failed(name.to_string());
        }
    }
    let Ok(data) = fs::read(&path) else {
        return ImageEvent::Failed(name.to_string());
    };
    let Ok(reader) = image::load_from_memory(&data) else {
        return ImageEvent::Failed(name.to_string());
    };
    let size = [reader.width() as usize, reader.height() as usize];
    let rgba = reader.to_rgba8();
    let color_image =
        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_flat_samples().as_slice());
    ImageEvent::Loaded(name.to_string(), color_image)
}

fn ddragon_version(client: &reqwest::blocking::Client) -> Option<String> {
    fs::read_to_string(VERSION_FILE)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            client
                .get("https://ddragon.leagueoflegends.com/api/versions.json")
                .send()
                .ok()
                .and_then(|r| r.json::<Vec<String>>().ok())
                .and_then(|v| v.first().cloned())
        })
}


impl App for HexApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.update_ui(ui);
    }
}
