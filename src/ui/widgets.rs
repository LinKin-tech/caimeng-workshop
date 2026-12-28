use crate::model::{ContentKind, TranslationStatus};
use crate::themes::{with_alpha, ThemeDef};
use crate::ui::theme::{contrast_text, kind_color};
use eframe::egui::{
    self, Align, Color32, Frame, InnerResponse, Layout, Margin, Response, RichText, Rounding,
    Stroke, Ui, Vec2,
};

pub fn card<R>(ui: &mut Ui, t: &ThemeDef, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    let p = t.p();
    Frame::none()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(t.radius))
        .inner_margin(Margin::same(16.0))
        .show(ui, add)
}

pub fn inset_card<R>(
    ui: &mut Ui,
    t: &ThemeDef,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let p = t.p();
    Frame::none()
        .fill(p.input_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(t.radius * 0.72))
        .inner_margin(Margin::same(12.0))
        .show(ui, add)
}

pub fn primary_button(ui: &mut Ui, t: &ThemeDef, text: &str, enabled: bool) -> Response {
    let p = t.p();
    let button = egui::Button::new(
        RichText::new(text)
            .color(if enabled {
                contrast_text(p.accent)
            } else {
                p.text_faint
            })
            .strong(),
    )
    .fill(if enabled { p.accent } else { p.card })
    .stroke(Stroke::new(1.0_f32, if enabled { p.accent } else { p.border }))
    .rounding(Rounding::same(t.radius * 0.58))
    .min_size(Vec2::new(0.0, 34.0));
    ui.add_enabled(enabled, button)
}

pub fn secondary_button(ui: &mut Ui, t: &ThemeDef, text: &str, enabled: bool) -> Response {
    let p = t.p();
    let button =
        egui::Button::new(RichText::new(text).color(if enabled { p.text } else { p.text_faint }))
            .fill(if enabled { p.card } else { p.input_bg })
            .stroke(Stroke::new(1.0_f32, p.border_strong))
            .rounding(Rounding::same(t.radius * 0.58))
            .min_size(Vec2::new(0.0, 34.0));
    ui.add_enabled(enabled, button)
}

pub fn soft_button(ui: &mut Ui, t: &ThemeDef, text: &str, enabled: bool) -> Response {
    let p = t.p();
    let button = egui::Button::new(RichText::new(text).color(if enabled {
        p.accent_hover
    } else {
        p.text_faint
    }))
    .fill(p.accent_soft)
    .stroke(Stroke::new(1.0_f32, with_alpha(p.accent, 120)))
    .rounding(Rounding::same(t.radius * 0.58))
    .min_size(Vec2::new(0.0, 34.0));
    ui.add_enabled(enabled, button)
}

pub fn danger_button(ui: &mut Ui, t: &ThemeDef, text: &str, enabled: bool) -> Response {
    let p = t.p();
    let button =
        egui::Button::new(RichText::new(text).color(if enabled { p.danger } else { p.text_faint }))
            .fill(with_alpha(p.danger, 26))
            .stroke(Stroke::new(1.0_f32, with_alpha(p.danger, 130)))
            .rounding(Rounding::same(t.radius * 0.58))
            .min_size(Vec2::new(0.0, 34.0));
    ui.add_enabled(enabled, button)
}

pub fn pill(ui: &mut Ui, _t: &ThemeDef, text: &str, color: Color32) {
    Frame::none()
        .fill(with_alpha(color, 28))
        .stroke(Stroke::new(1.0_f32, with_alpha(color, 110)))
        .rounding(Rounding::same(99.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(color).strong());
        });
}

pub fn kind_pill(ui: &mut Ui, t: &ThemeDef, kind: ContentKind) {
    pill(
        ui,
        t,
        &format!("{} {}", kind.glyph(), kind.label()),
        kind_color(t, kind),
    );
}

pub fn status_color(t: &ThemeDef, status: TranslationStatus) -> Color32 {
    let p = t.p();
    match status {
        TranslationStatus::Pending => p.text_muted,
        TranslationStatus::GlossaryReused => p.secondary,
        TranslationStatus::ExternalReused => p.accent_hover,
        TranslationStatus::AiDraft => p.accent_hover,
        TranslationStatus::Edited => p.warning,
        TranslationStatus::Approved => p.success,
        TranslationStatus::Skipped => p.text_faint,
    }
}

pub fn status_pill(ui: &mut Ui, t: &ThemeDef, status: TranslationStatus) {
    pill(ui, t, status.label(), status_color(t, status));
}

pub fn section_header(ui: &mut Ui, t: &ThemeDef, title: &str, subtitle: &str) {
    let p = t.p();
    ui.label(RichText::new(title).size(18.0).strong().color(p.text));
    if !subtitle.is_empty() {
        ui.add_space(1.0);
        ui.label(RichText::new(subtitle).size(12.5).color(p.text_muted));
    }
}

pub fn stat_tile(
    ui: &mut Ui,
    t: &ThemeDef,
    label: &str,
    value: &str,
    hint: &str,
    color: Color32,
) -> Response {
    let p = t.p();
    Frame::none()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(t.radius))
        .inner_margin(Margin::same(15.0))
        .show(ui, |ui| {
            ui.set_min_width(132.0);
            ui.set_min_height(82.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").size(11.0).color(color));
                ui.label(RichText::new(label).size(12.5).color(p.text_muted));
            });
            ui.label(RichText::new(value).size(25.0).strong().color(p.text));
            ui.label(RichText::new(hint).size(11.0).color(p.text_faint));
        })
        .response
}

pub fn progress_bar(ui: &mut Ui, t: &ThemeDef, fraction: f32, height: f32) -> Response {
    let p = t.p();
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(height * 0.5), p.input_bg);
    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.001 {
        let mut fill = rect;
        fill.set_width((rect.width() * frac).max(height));
        painter.rect_filled(fill, Rounding::same(height * 0.5), p.accent);
    }
    response
}

pub fn empty_state(ui: &mut Ui, t: &ThemeDef, glyph: &str, title: &str, body: &str) {
    let p = t.p();
    ui.vertical_centered(|ui| {
        ui.add_space(26.0);
        ui.label(RichText::new(glyph).size(46.0).color(p.accent));
        ui.add_space(4.0);
        ui.label(RichText::new(title).size(18.0).strong().color(p.text));
        ui.add_space(3.0);
        ui.label(RichText::new(body).size(13.0).color(p.text_muted));
        ui.add_space(22.0);
    });
}

pub fn kv_row(ui: &mut Ui, t: &ThemeDef, key: &str, value: &str) {
    let p = t.p();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(key).size(12.5).color(p.text_faint));
        ui.label(RichText::new(value).size(12.5).color(p.text_muted));
    });
}

pub fn field_label(ui: &mut Ui, t: &ThemeDef, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(t.p().text_muted));
}

pub fn theme_chip(ui: &mut Ui, t: &ThemeDef, selected: bool) -> Response {
    let p = t.p();
    let response =
        ui.add(
            egui::Button::new(RichText::new(format!("◐ {}", t.name)).size(12.0).color(
                if selected {
                    p.accent_hover
                } else {
                    p.text_muted
                },
            ))
            .fill(if selected { p.accent_soft } else { p.card })
            .stroke(Stroke::new(1.0_f32, if selected { p.accent } else { p.border }))
            .rounding(Rounding::same(99.0)),
        );
    response
}

pub fn hstack<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    ui.with_layout(Layout::left_to_right(Align::Center), add)
}
