use super::*;


/// 直角预览开关：true = 所有圆角归零（英雄联盟风格的锐利边角）。
/// 想还原只需改回 false，各处原有的圆角数值都原样保留。
pub(super) const SHARP_CORNERS: bool = true;

/// 控件圆角（CornerRadius）：直角预览开启时归零。
pub(super) fn corner(n: u8) -> egui::CornerRadius {
    egui::CornerRadius::same(if SHARP_CORNERS { 0 } else { n })
}

/// 手绘圆角（f32）：直角预览开启时归零。
pub(super) fn corner_f(n: f32) -> f32 {
    if SHARP_CORNERS { 0.0 } else { n }
}

pub fn configure_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();

    // 1. Window & Panel Basics
    // 主窗口自绘背景（见 mod.rs 的 panel_frame），window_fill 只影响下拉弹窗与提示框：
    // 留透明的话展开的下拉会直接透出底下的卡片，文字叠字看不清。
    visuals.window_fill = Color32::from_rgb(6, 16, 28);
    visuals.menu_corner_radius = corner(4);
    visuals.panel_fill = Color32::from_rgb(1, 10, 19); // Deep Hextech Blue
    visuals.window_corner_radius = corner(8);

    // 2. Backgrounds for different layers
    visuals.faint_bg_color = Color32::from_rgb(5, 15, 25);
    visuals.extreme_bg_color = Color32::from_rgb(1, 10, 19); // Input/TextEdit fixed to Deep Blue

    // 3. Widget States
    // Non-interactive (Labels, containers)
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(10, 20, 30);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, Color32::from_gray(200));
    visuals.widgets.noninteractive.corner_radius = corner(4);

    // Inactive (Buttons, Checkboxes)
    // IMPORTANT: bg_fill here controls the checkbox background and unhovered button background!
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(20, 30, 40);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(20, 30, 40);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(220, 220, 220)); // Bright Silver Text
    visuals.widgets.inactive.corner_radius = corner(3);

    // Hovered
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0, 90, 130); // Hextech Interact Blue
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE); // Force White Text
    visuals.widgets.hovered.corner_radius = corner(3);

    // Active (Click / Drag / Checked)
    visuals.widgets.active.bg_fill = Color32::from_rgb(200, 170, 110); // Hextech Gold
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = corner(3);

    // Open (Dropdowns)
    visuals.widgets.open.bg_fill = Color32::from_rgb(10, 25, 40);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.open.corner_radius = corner(6);

    // Selection (Text select)
    visuals.selection.bg_fill = Color32::from_rgb(0, 90, 130);
    visuals.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);

    ctx.set_visuals(visuals);
    // 紧凑间距：悬挂角落小工具，卡片内垂直间距收紧。
    // button_padding / interact_size 固定为 0.29 的取值：0.38 默认翻倍，
    // 会让按钮热区、输入框、胶囊整体变宽变高，破坏既有的像素级对齐。
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing.y = 6.0;
        s.spacing.button_padding = egui::vec2(4.0, 1.0);
        s.spacing.interact_size.y = 18.0;
    });
}

/// 海克斯风格复选框：选中时边框与勾号为亮金色（#C8AA6E），圆角硬朗，悬停仅亮度提升。
pub(super) fn hex_checkbox(
    ui: &mut egui::Ui,
    checked: &mut bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    let icon_width = ui.spacing().icon_width;
    let icon_spacing = ui.spacing().icon_spacing;
    let text = text.into();
    let wrap_width = ui.available_width() - (icon_width + icon_spacing);
    let galley = text.into_galley(ui, None, wrap_width, egui::TextStyle::Button);
    let mut desired = egui::vec2(icon_width + icon_spacing + galley.size().x, galley.size().y);
    desired.y = desired.y.max(icon_width).max(ui.spacing().interact_size.y);
    let (rect, mut resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let (small, big) = ui.spacing().icon_rectangles(rect);
        let enabled = ui.is_enabled();
        let hovered = resp.hovered();
        let gold = Color32::from_rgb(200, 170, 110);
        let mut border = if *checked { gold } else { Color32::from_rgb(72, 88, 104) };
        let mut fill = Color32::from_rgb(16, 26, 38);
        if hovered {
            border = border.gamma_multiply(1.3);
            fill = fill.gamma_multiply(1.3);
        }
        if !enabled {
            border = border.gamma_multiply(0.45);
            fill = fill.gamma_multiply(0.45);
        }
        ui.painter().rect(
            big,
            corner_f(3.0),
            fill,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Outside,
        );
        if *checked {
            let mark = if enabled { gold } else { gold.gamma_multiply(0.45) };
            ui.painter().add(egui::Shape::line(
                vec![
                    egui::pos2(small.left(), small.center().y),
                    egui::pos2(small.center().x, small.bottom()),
                    egui::pos2(small.right(), small.top()),
                ],
                egui::Stroke::new(1.6, mark),
            ));
        }
        let text_color = if !enabled {
            Color32::from_gray(110)
        } else if hovered {
            Color32::WHITE
        } else {
            Color32::from_rgb(222, 226, 230)
        };
        ui.painter().galley(
            egui::pos2(
                rect.min.x + icon_width + icon_spacing,
                rect.center().y - 0.5 * galley.size().y,
            ),
            galley,
            text_color,
        );
    }
    resp
}

/// 状态胶囊按钮：底色表达状态，悬停仅亮度提升（不染主色），按下略压暗。
/// 尺寸用 allocate_exact_size 钉死：egui 的 Button 在悬停/按下时高度会变，
/// 而窗口高度由内容推导，内容高度随悬停抖动会形成 InnerSize ↔ 悬停丢失的无限重绘。
pub(super) fn state_pill(
    ui: &mut egui::Ui,
    text: egui::RichText,
    base: Color32,
    min_size: egui::Vec2,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(min_size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.is_pointer_button_down_on() {
            base.gamma_multiply(0.82)
        } else if resp.hovered() {
            base.gamma_multiply(1.28)
        } else {
            base
        };
        let text: egui::WidgetText = text.into();
        let galley = text.into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
        let painter = ui.painter();
        painter.rect(
            rect,
            corner_f(min_size.y * 0.5),
            fill,
            egui::Stroke::new(1.0, base.gamma_multiply(1.5)),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            egui::pos2(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            Color32::PLACEHOLDER,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// 头像缺失时的占位字符：取称号首字，保证槽位不塌陷。
pub(super) fn hero_initial(title: &str) -> String {
    title
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "?".into())
}

/// 头像未就绪（后台下载/解码中）时的占位方块：暗底 + 称号首字，
/// 避免行内出现看不出是加载中的空洞。
pub(super) fn paint_avatar_placeholder(ui: &egui::Ui, rect: egui::Rect, title: &str, radius: f32) {
    ui.painter()
        .rect_filled(rect, corner_f(radius), Color32::from_rgb(16, 26, 38));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        hero_initial(title),
        egui::FontId::proportional((rect.height() * 0.55).max(9.0)),
        Color32::from_gray(130),
    );
}

/// 行内头像占位：先占位再绘制，尺寸与真实头像一致，文字不会随加载状态跳动。
pub(super) fn avatar_placeholder(
    ui: &mut egui::Ui,
    size: f32,
    radius: f32,
    title: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    paint_avatar_placeholder(ui, rect, title, radius);
    resp
}

/// 选中对勾：用线段绘制。字体缺 ✓ 字形时会显示成方框（口），线段不受字体影响。
pub(super) fn paint_check(ui: &egui::Ui, center: egui::Pos2, size: f32, color: Color32) {
    let p1 = center + egui::vec2(-0.42 * size, 0.04 * size);
    let p2 = center + egui::vec2(-0.12 * size, 0.34 * size);
    let p3 = center + egui::vec2(0.46 * size, -0.34 * size);
    let stroke = egui::Stroke::new((size * 0.16).max(1.4), color);
    ui.painter().line_segment([p1, p2], stroke);
    ui.painter().line_segment([p2, p3], stroke);
}

/// 1px 暗金分割线，用于功能分组（自动化流程 / 社交伪装）。
pub(super) fn gold_divider(ui: &mut egui::Ui) {
    ui.add_space(3.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(96, 74, 38));
    ui.add_space(3.0);
}

/// 标题栏窗口按钮：统一 22x22 微圆角热区，平时透明，hover 高亮指定色。
pub(super) fn title_button(ui: &mut egui::Ui, glyph: &str, fg: Color32, hover: Color32) -> egui::Response {
    let saved = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = Color32::TRANSPARENT;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = egui::Stroke::NONE;
        w.inactive.fg_stroke = egui::Stroke::new(1.0, fg);
        w.inactive.corner_radius = corner(3);
        w.hovered.bg_fill = hover;
        w.hovered.weak_bg_fill = hover;
        w.hovered.bg_stroke = egui::Stroke::NONE;
        w.hovered.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
        w.hovered.corner_radius = corner(3);
        w.active.bg_fill = hover.gamma_multiply(0.8);
        w.active.weak_bg_fill = hover.gamma_multiply(0.8);
        w.active.bg_stroke = egui::Stroke::NONE;
        w.active.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
        w.active.corner_radius = corner(3);
    }
    let resp = ui.add(egui::Button::new(glyph).min_size(egui::vec2(22.0, 22.0)));
    ui.visuals_mut().widgets = saved;
    resp
}

/// 标题栏置顶按钮：矢量图钉。字体缺 ↻ 字形会渲染成方框，故与对勾一样改为线段绘制。
/// 启用与关闭用同一套几何，只靠金色与淡金底色区分，避免图标高度随状态跳动。
pub(super) fn title_pin_button(
    ui: &mut egui::Ui,
    on: bool,
    fg: Color32,
    hover: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.hovered() {
            painter.rect_filled(rect, corner_f(3.0), hover);
        } else if on {
            painter.rect_filled(rect, corner_f(3.0), Color32::from_rgba_unmultiplied(220, 190, 120, 30));
        }
        let color = if on {
            Color32::from_rgb(220, 190, 120)
        } else if resp.hovered() {
            Color32::WHITE
        } else {
            fg
        };
        let stroke = egui::Stroke::new(1.4, color);
        let c = rect.center();
        // 图钉：顶部横梁 + 针身 + 针尖
        let y = c.y - 0.5;
        painter.line_segment(
            [egui::pos2(c.x - 4.5, y - 4.0), egui::pos2(c.x + 4.5, y - 4.0)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(c.x - 2.5, y - 4.0), egui::pos2(c.x - 2.5, y + 1.5)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(c.x + 2.5, y - 4.0), egui::pos2(c.x + 2.5, y + 1.5)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(c.x - 4.0, y + 1.5), egui::pos2(c.x + 4.0, y + 1.5)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(c.x, y + 1.5), egui::pos2(c.x, y + 6.0)],
            stroke,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// 标题栏状态按钮：宽高恒定（宽按最长文案取），悬停仅提亮底色。
/// 与 state_pill 同理：egui::Button 的悬停/按下视觉会改变控件尺寸，
/// 标题栏高度变化同样会形成 InnerSize ↔ 悬停丢失的无限重绘；
/// 文案宽度随状态变化还会让整排标题栏控件左右挪动。
pub(super) fn title_status_button(
    ui: &mut egui::Ui,
    text: &str,
    base: Color32,
    fg: Color32,
    width: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.is_pointer_button_down_on() {
            base.gamma_multiply(0.82)
        } else if resp.hovered() {
            base.gamma_multiply(1.28)
        } else {
            base
        };
        let galley = egui::WidgetText::from(egui::RichText::new(text).color(fg))
            .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
        let painter = ui.painter();
        painter.rect(
            rect,
            corner_f(4.0),
            fill,
            egui::Stroke::new(1.0, base.gamma_multiply(1.8)),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            egui::pos2(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            Color32::PLACEHOLDER,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// 输入框 / 下拉框描边：未聚焦钢蓝，悬停与展开亮金。
/// 0.38 的 inactive 描边默认是 NONE，输入框与下拉框因此失去边框；
/// open 圆角默认 6（其余状态是 3），下拉展开时圆角会突然变大。
pub(super) fn with_input_border<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let gold = Color32::from_rgb(200, 170, 110);
    let saved = ui.visuals().widgets.clone();
    let saved_selection = ui.visuals().selection;
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(60, 74, 90));
        w.hovered.bg_stroke = egui::Stroke::new(1.0, gold);
        w.active.bg_stroke = egui::Stroke::new(1.0, gold);
        w.open.bg_stroke = egui::Stroke::new(1.0, gold);
        w.open.corner_radius = corner(3);
        // 聚焦的输入框不取 active.bg_stroke，而是取 selection.stroke（主题默认纯白），
        // 不覆盖的话展开列表时输入框会是一圈刺眼的白边。
        ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, gold);
    }
    let out = add(ui);
    ui.visuals_mut().widgets = saved;
    ui.visuals_mut().selection = saved_selection;
    out
}

/// 倒计时输入：未启用锁定时文字变灰，但仍可修改。
pub(super) fn countdown(ui: &mut egui::Ui, on: bool, val: &mut u64) -> bool {
    let saved = ui.visuals().widgets.clone();
    let c = if on {
        Color32::from_gray(210)
    } else {
        Color32::from_gray(110)
    };
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.fg_stroke = egui::Stroke::new(1.0, c);
        w.hovered.fg_stroke = egui::Stroke::new(1.0, c);
        w.active.fg_stroke = egui::Stroke::new(1.0, c);
    }
    ui.label(egui::RichText::new("倒计时:").color(c));
    let changed = ui
        .add(egui::DragValue::new(val).range(1..=30).suffix("s"))
        .changed();
    ui.visuals_mut().widgets = saved;
    changed
}
