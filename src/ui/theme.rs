use crate::model::ContentKind;
use crate::themes::{with_alpha, PatternKind, ThemeDef};
use eframe::egui::{self, Color32, FontId, Margin, Rounding, Stroke, Ui};

pub fn contrast_text(bg: Color32) -> Color32 {
    let lum = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if lum > 150.0 {
        Color32::from_rgb(0x12, 0x14, 0x1a)
    } else {
        Color32::from_rgb(0xfa, 0xfa, 0xff)
    }
}

pub fn kind_color(t: &ThemeDef, kind: ContentKind) -> Color32 {
    let p = t.p();
    match kind {
        ContentKind::Mod => p.accent,
        ContentKind::ResourcePack => p.secondary,
        ContentKind::ShaderPack => p.warning,
        ContentKind::QuestBook => p.success,
        ContentKind::KubeJs => p.accent_hover,
        ContentKind::Plugin => p.danger,
        ContentKind::Other => p.text_muted,
    }
}

pub fn apply(ctx: &egui::Context, t: &ThemeDef) {
    let p = t.p();
    let mut style = (*ctx.style()).clone();
    let mut visuals = if t.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = t.is_dark;
    let radius = Rounding::same(t.radius * 0.55);
    let w = &mut visuals.widgets;
    w.noninteractive = egui::style::WidgetVisuals {
        bg_fill: p.panel,
        weak_bg_fill: p.panel,
        bg_stroke: Stroke::new(1.0_f32, p.border),
        rounding: radius,
        fg_stroke: Stroke::new(1.0_f32, p.text),
        expansion: 0.0,
    };
    w.inactive = egui::style::WidgetVisuals {
        bg_fill: p.card,
        weak_bg_fill: p.card,
        bg_stroke: Stroke::new(1.0_f32, p.border),
        rounding: radius,
        fg_stroke: Stroke::new(1.0_f32, p.text),
        expansion: 0.0,
    };
    w.hovered = egui::style::WidgetVisuals {
        bg_fill: p.card_hover,
        weak_bg_fill: p.card_hover,
        bg_stroke: Stroke::new(1.0_f32, p.border_strong),
        rounding: radius,
        fg_stroke: Stroke::new(1.0_f32, p.text),
        expansion: 0.0,
    };
    w.active = egui::style::WidgetVisuals {
        bg_fill: p.accent_soft,
        weak_bg_fill: p.accent_soft,
        bg_stroke: Stroke::new(1.0_f32, p.accent),
        rounding: radius,
        fg_stroke: Stroke::new(1.0_f32, p.text),
        expansion: 0.0,
    };
    w.open = egui::style::WidgetVisuals {
        bg_fill: p.card_hover,
        weak_bg_fill: p.card_hover,
        bg_stroke: Stroke::new(1.0_f32, p.border_strong),
        rounding: radius,
        fg_stroke: Stroke::new(1.0_f32, p.text),
        expansion: 0.0,
    };
    visuals.selection.bg_fill = p.selection;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.panel;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.window_rounding = Rounding::same(t.radius);
    visuals.menu_rounding = Rounding::same(t.radius * 0.6);
    visuals.extreme_bg_color = p.input_bg;
    visuals.faint_bg_color = p.bg_alt;
    visuals.code_bg_color = p.input_bg;
    visuals.hyperlink_color = p.secondary;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;
    visuals.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 28.0,
        spread: 0.0,
        color: with_alpha(p.shadow, if t.is_dark { 170 } else { 70 }),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 6.0),
        blur: 18.0,
        spread: 0.0,
        color: with_alpha(p.shadow, if t.is_dark { 120 } else { 50 }),
    };
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style.visuals = visuals;
    style.text_styles = [
        (egui::TextStyle::Small, FontId::proportional(11.5)),
        (egui::TextStyle::Body, FontId::proportional(14.0)),
        (egui::TextStyle::Button, FontId::proportional(14.0)),
        (egui::TextStyle::Heading, FontId::proportional(21.0)),
        (egui::TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into_iter()
    .collect();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(36.0, 32.0);
    style.spacing.window_margin = Margin::same(14.0);
    style.spacing.menu_margin = Margin::same(8.0);
    ctx.set_style(style);
}

fn hash01(mut n: u32) -> f32 {
    n = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    n = ((n >> 15) ^ n).wrapping_mul(2_246_822_519);
    n = ((n >> 13) ^ n).wrapping_mul(3_266_489_917);
    n = (n >> 16) ^ n;
    (n & 0x00ff_ffff) as f32 / 16_777_215.0
}

/// 绘制原创主题纹样，透明度很低，不干扰前景内容。
pub fn paint_backdrop(ui: &Ui, t: &ThemeDef) {
    let rect = ui.max_rect();
    if rect.width() < 10.0 || rect.height() < 10.0 {
        return;
    }
    let p = t.p();
    let painter = ui.painter().with_clip_rect(rect);
    let w = rect.width();
    let h = rect.height();
    match t.pattern {
        PatternKind::Constellations => {
            let mut pts: Vec<(egui::Pos2, f32)> = Vec::new();
            for i in 0..46u32 {
                let x = rect.left() + hash01(i * 7 + 1) * w;
                let y = rect.top() + hash01(i * 13 + 5) * h;
                let s = 0.7 + hash01(i * 29 + 3) * 1.9;
                let col = if i % 5 == 0 {
                    p.secondary
                } else if i % 3 == 0 {
                    p.accent_hover
                } else {
                    p.text_faint
                };
                painter.circle_filled(
                    egui::pos2(x, y),
                    s,
                    with_alpha(col, 46 + (hash01(i + 91) * 60.0) as u8),
                );
                pts.push((egui::pos2(x, y), s));
            }
            for (i, (a, _)) in pts.iter().enumerate() {
                for (b, _) in pts.iter().skip(i + 1) {
                    let d = a.distance(*b);
                    if d < 130.0 && d > 24.0 && (i + (b.x as usize)) % 3 == 0 {
                        painter.line_segment([*a, *b], Stroke::new(0.8_f32, with_alpha(p.accent, 16)));
                    }
                }
            }
            for i in 0..5u32 {
                let c = egui::pos2(
                    rect.left() + hash01(i * 53 + 11) * w,
                    rect.top() + hash01(i * 71 + 17) * h,
                );
                paint_sparkle(
                    &painter,
                    c,
                    5.0 + hash01(i + 7) * 5.0,
                    with_alpha(p.accent_hover, 70),
                );
            }
        }
        PatternKind::Mist => {
            for i in 0..6u32 {
                let cx = rect.left() + hash01(i * 31 + 3) * w;
                let cy = rect.top() + (0.1 + 0.16 * i as f32) * h;
                let r = 180.0 + hash01(i * 17 + 5) * 220.0;
                let col = if i % 2 == 0 { p.secondary } else { p.accent };
                painter.circle_filled(
                    egui::pos2(cx, cy),
                    r,
                    with_alpha(col, if t.is_dark { 14 } else { 16 }),
                );
            }
            for i in 0..14u32 {
                let x = rect.left() + i as f32 * 92.0 + hash01(i + 40) * 30.0;
                let y = rect.top() + hash01(i * 19 + 2) * h * 0.9;
                painter.line_segment(
                    [egui::pos2(x, y), egui::pos2(x + 150.0, y - 70.0)],
                    Stroke::new(1.0_f32, with_alpha(p.accent, 12)),
                );
            }
        }
        PatternKind::Embers => {
            for i in 0..30u32 {
                let x = rect.left() + hash01(i * 23 + 9) * w;
                let y = rect.top() + (0.25 + hash01(i * 41 + 2) * 0.75) * h;
                let r = 1.0 + hash01(i * 11 + 4) * 2.6;
                let col = if i % 3 == 0 { p.secondary } else { p.accent };
                painter.circle_filled(
                    egui::pos2(x, y),
                    r,
                    with_alpha(col, 34 + (hash01(i + 77) * 60.0) as u8),
                );
                if i % 4 == 0 {
                    painter.line_segment(
                        [egui::pos2(x, y), egui::pos2(x + 3.0, y - 26.0)],
                        Stroke::new(1.2_f32, with_alpha(col, 34)),
                    );
                }
            }
            for i in 0..3u32 {
                let cx = rect.left() + (0.2 + 0.3 * i as f32) * w;
                painter.circle_filled(
                    egui::pos2(cx, rect.top() + h * 0.95),
                    240.0,
                    with_alpha(p.accent, 10),
                );
            }
        }
        PatternKind::Waves => {
            for layer in 0..5u32 {
                let mut pts = Vec::new();
                let base = rect.bottom() - 20.0 - layer as f32 * 34.0;
                let amp = 10.0 + layer as f32 * 3.0;
                let mut x = rect.left();
                while x <= rect.right() + 8.0 {
                    let phase = (x - rect.left()) * 0.011 + layer as f32 * 0.9;
                    pts.push(egui::pos2(
                        x,
                        base + phase.sin() * amp + (phase * 0.5).cos() * 5.0,
                    ));
                    x += 8.0;
                }
                let col = if layer % 2 == 0 {
                    p.accent
                } else {
                    p.secondary
                };
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(1.4_f32, with_alpha(col, 26 + layer as u8 * 4)),
                ));
            }
            for i in 0..4u32 {
                let c = egui::pos2(
                    rect.right() - 80.0 - i as f32 * 54.0,
                    rect.top() + 80.0 + i as f32 * 26.0,
                );
                painter.circle_stroke(
                    c,
                    40.0 + i as f32 * 26.0,
                    Stroke::new(1.2_f32, with_alpha(p.secondary, 22)),
                );
            }
        }
        PatternKind::Petals => {
            for i in 0..26u32 {
                let cx = rect.left() + hash01(i * 37 + 5) * w;
                let cy = rect.top() + hash01(i * 61 + 9) * h;
                let s = 5.0 + hash01(i * 13 + 1) * 8.0;
                let rot = hash01(i * 29 + 7) * std::f32::consts::TAU;
                let col = if i % 3 == 0 { p.secondary } else { p.accent };
                let pts: Vec<egui::Pos2> = (0..8)
                    .map(|k| {
                        let a = rot + k as f32 * std::f32::consts::TAU / 8.0;
                        let rr = if k % 2 == 0 { s } else { s * 0.38 };
                        egui::pos2(cx + a.cos() * rr, cy + a.sin() * rr * 0.72)
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(
                    pts,
                    with_alpha(col, 26 + (hash01(i + 3) * 34.0) as u8),
                    Stroke::NONE,
                ));
            }
            for i in 0..4u32 {
                let cx = rect.left() + hash01(i * 97 + 13) * w;
                let cy = rect.top() + hash01(i * 43 + 3) * h;
                painter.circle_filled(egui::pos2(cx, cy), 190.0, with_alpha(p.accent_soft, 22));
            }
        }
        PatternKind::Grid => {
            let step = 46.0;
            let mut x = rect.left();
            let mut i = 0;
            while x <= rect.right() {
                painter.line_segment(
                    [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                    Stroke::new(1.0_f32, with_alpha(p.border, if i % 4 == 0 { 60 } else { 28 })),
                );
                x += step;
                i += 1;
            }
            let mut y = rect.top();
            let mut j = 0;
            while y <= rect.bottom() {
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    Stroke::new(1.0_f32, with_alpha(p.border, if j % 4 == 0 { 60 } else { 28 })),
                );
                y += step;
                j += 1;
            }
            for k in 0..8u32 {
                let gx =
                    rect.left() + (hash01(k * 7 + 1) * (w / step).floor().max(1.0)) as f32 * step;
                let gy =
                    rect.top() + (hash01(k * 11 + 3) * (h / step).floor().max(1.0)) as f32 * step;
                let col = with_alpha(p.accent, 70);
                painter.line_segment(
                    [egui::pos2(gx - 5.0, gy), egui::pos2(gx + 5.0, gy)],
                    Stroke::new(1.2_f32, col),
                );
                painter.line_segment(
                    [egui::pos2(gx, gy - 5.0), egui::pos2(gx, gy + 5.0)],
                    Stroke::new(1.2_f32, col),
                );
            }
        }
    }
}

pub fn paint_sparkle(painter: &egui::Painter, c: egui::Pos2, r: f32, col: Color32) {
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0 - std::f32::consts::FRAC_PI_2;
        let rr = if i % 2 == 0 { r } else { r * 0.28 };
        pts.push(egui::pos2(c.x + a.cos() * rr, c.y + a.sin() * rr));
    }
    painter.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

pub fn paint_logo(painter: &egui::Painter, center: egui::Pos2, r: f32, t: &ThemeDef) {
    let p = t.p();
    painter.circle_filled(center, r, p.accent_soft);
    painter.circle_stroke(center, r - 1.0, Stroke::new(1.6_f32, with_alpha(p.accent, 200)));
    paint_sparkle(painter, center, r * 0.62, p.accent);
    painter.circle_filled(
        egui::pos2(center.x + r * 0.5, center.y - r * 0.5),
        r * 0.16,
        p.secondary,
    );
    painter.circle_filled(
        egui::pos2(center.x - r * 0.55, center.y + r * 0.42),
        r * 0.09,
        p.secondary,
    );
}
