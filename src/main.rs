//! Azz Audio - a lightweight, Audacity-style audio editor.
#![allow(unused_crate_dependencies)]
#![allow(dead_code)]
//!
//! Stage 1: application shell
//!   * main window with the classic light-gray Audacity look
//!   * menu bar, transport toolbar and edit toolbar
//!   * timeline placeholder with amplitude ruler, selection and playhead
//!   * selection toolbar footer with editable `00:00:00.000` time displays
//!   * Preferences window (shortcuts, cache, spectrogram, FFmpeg) saved to `config.toml`

mod app;
mod cache;
mod config;
mod ffmpeg;
mod footer;
mod icons;
mod prefs;
mod project;
mod shortcuts;
mod theme;
mod time_field;
mod timefmt;
mod timeline;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Azz Audio")
            .with_app_id("azz-audio")
            .with_inner_size([1160.0, 600.0])
            .with_min_inner_size([900.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Azz Audio",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::AzzAudioApp::new(cc)))
        }),
    )
}
