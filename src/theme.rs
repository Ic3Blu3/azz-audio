//! The classic Audacity light-gray theme.

use egui::{Color32, CornerRadius, Stroke, style::WidgetVisuals};

// Panels and chrome -----------------------------------------------------------
pub const PANEL_BG: Color32 = Color32::from_rgb(0xDC, 0xDC, 0xDC);
pub const TOOLBAR_BG: Color32 = Color32::from_rgb(0xE6, 0xE6, 0xE6);
pub const RULER_BG: Color32 = Color32::from_rgb(0xE0, 0xE0, 0xE0);
pub const BORDER: Color32 = Color32::from_rgb(0xA6, 0xA6, 0xA6);
pub const BORDER_DARK: Color32 = Color32::from_rgb(0x70, 0x70, 0x70);
pub const TEXT: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
pub const TEXT_DISABLED: Color32 = Color32::from_rgb(0x96, 0x96, 0x96);
pub const ERROR: Color32 = Color32::from_rgb(0xB0, 0x00, 0x00);

// Waveform / track area -------------------------------------------------------
pub const TRACK_BG: Color32 = Color32::from_rgb(0xE9, 0xE9, 0xE9);
pub const CLIP_BG: Color32 = Color32::from_rgb(0xD2, 0xD2, 0xD2);
pub const ZERO_LINE: Color32 = Color32::from_rgb(0x50, 0x50, 0x50);
pub const WAVE_OUTER: Color32 = Color32::from_rgb(0x32, 0x32, 0x96);
pub const WAVE_RMS: Color32 = Color32::from_rgb(0x64, 0x64, 0xDC);
pub const TIMELINE_EMPTY: Color32 = Color32::from_rgb(0xB4, 0xB4, 0xB4);

// Selection / playhead --------------------------------------------------------
pub const SELECTION: Color32 = Color32::from_rgb(0x33, 0x55, 0xAA);
pub const SELECTION_FILL: Color32 = Color32::from_rgba_premultiplied(0x33, 0x55, 0xAA, 0x50);
pub const PLAYHEAD: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);

// Transport colors ------------------------------------------------------------
pub const PLAY_GREEN: Color32 = Color32::from_rgb(0x00, 0x90, 0x20);
pub const PAUSE_BLUE: Color32 = Color32::from_rgb(0x00, 0x20, 0xA0);
pub const STOP_ORANGE: Color32 = Color32::from_rgb(0xE0, 0x70, 0x00);
pub const RECORD_RED: Color32 = Color32::from_rgb(0xC0, 0x00, 0x00);

/// Installs the theme on a freshly created egui context.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);

    ctx.all_styles_mut(|style| {
        style.visuals = visuals();
        style.spacing.item_spacing = egui::vec2(6.0, 3.0);
        style.spacing.button_padding = egui::vec2(7.0, 3.0);
        style.spacing.menu_margin = egui::Margin::same(4);
        style.spacing.interact_size = egui::vec2(28.0, 20.0);
        style.spacing.slider_width = 120.0;
        style.spacing.combo_width = 90.0;
        style.spacing.menu_width = 240.0;
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(13.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::proportional(13.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::proportional(11.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::proportional(15.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            egui::FontId::monospace(13.0),
        );
    });
}

fn widget(bg: Color32, weak_bg: Color32, stroke: Color32, text: Color32) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: weak_bg,
        bg_stroke: Stroke::new(1.0, stroke),
        corner_radius: CornerRadius::same(2),
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    }
}

pub fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::light();
    v.dark_mode = false;

    v.panel_fill = PANEL_BG;
    v.window_fill = PANEL_BG;
    v.window_stroke = Stroke::new(1.0, BORDER_DARK);
    v.window_corner_radius = CornerRadius::same(3);
    v.menu_corner_radius = CornerRadius::same(2);
    v.extreme_bg_color = Color32::WHITE;
    v.text_edit_bg_color = Some(Color32::WHITE);
    v.faint_bg_color = Color32::from_rgb(0xEF, 0xEF, 0xEF);
    v.code_bg_color = Color32::from_rgb(0xF2, 0xF2, 0xF2);
    v.hyperlink_color = Color32::from_rgb(0x00, 0x33, 0x99);
    v.warn_fg_color = Color32::from_rgb(0xA0, 0x50, 0x00);
    v.error_fg_color = Color32::from_rgb(0xB0, 0x00, 0x00);
    v.selection = egui::style::Selection {
        bg_fill: SELECTION,
        stroke: Stroke::new(1.0, Color32::WHITE),
    };

    v.widgets.noninteractive = widget(PANEL_BG, PANEL_BG, BORDER, TEXT);
    v.widgets.inactive = widget(
        Color32::from_rgb(0xE4, 0xE4, 0xE4),
        Color32::from_rgb(0xE4, 0xE4, 0xE4),
        BORDER,
        TEXT,
    );
    v.widgets.hovered = widget(
        Color32::from_rgb(0xF4, 0xF4, 0xF4),
        Color32::from_rgb(0xF4, 0xF4, 0xF4),
        BORDER_DARK,
        TEXT,
    );
    v.widgets.active = widget(
        Color32::from_rgb(0xC8, 0xC8, 0xC8),
        Color32::from_rgb(0xC8, 0xC8, 0xC8),
        BORDER_DARK,
        TEXT,
    );
    v.widgets.open = widget(
        Color32::from_rgb(0xD8, 0xD8, 0xD8),
        Color32::from_rgb(0xD8, 0xD8, 0xD8),
        BORDER_DARK,
        TEXT,
    );

    v
}

/// Standard outer frame used by the toolbar rows.
pub fn toolbar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(TOOLBAR_BG)
        .inner_margin(egui::Margin::symmetric(4, 3))
        .stroke(Stroke::new(1.0, BORDER))
}

/// Frame used by the footer (selection toolbar).
pub fn footer_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(TOOLBAR_BG)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .stroke(Stroke::new(1.0, BORDER))
}
