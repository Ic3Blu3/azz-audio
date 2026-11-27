//! Preferences window: keyboard shortcuts, cache storage, spectrogram quality
//! and the FFmpeg library tab. Every change is persisted to `config.toml`.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use egui::{RichText, Ui};

use crate::config::{
    self, ColorScheme, Config, FFT_SIZES, FfmpegMode, FftWindow, FreqScale,
};
use crate::ffmpeg::{self, Detection, DownloadMsg};
use crate::shortcuts;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsTab {
    Shortcuts,
    Cache,
    Spectrogram,
    Ffmpeg,
}

impl PrefsTab {
    const ALL: [PrefsTab; 4] = [
        PrefsTab::Shortcuts,
        PrefsTab::Cache,
        PrefsTab::Spectrogram,
        PrefsTab::Ffmpeg,
    ];

    fn label(self) -> &'static str {
        match self {
            PrefsTab::Shortcuts => "Atalhos de Teclado",
            PrefsTab::Cache => "Armazenamento de Cache",
            PrefsTab::Spectrogram => "Qualidade do Espectrograma",
            PrefsTab::Ffmpeg => "Biblioteca FFmpeg",
        }
    }
}

pub struct PrefsState {
    pub open: bool,
    pub tab: PrefsTab,
    pub capturing: Option<String>,
    pub update_rx: Option<Receiver<DownloadMsg>>,
    pub update_progress: f32,
    pub update_message: String,
    pub updating: bool,
    pub cache_size: u64,
    pub cache_checked_at: f64,
    pub cache_message: String,
    pub clear_confirm: bool,
}

impl Default for PrefsState {
    fn default() -> Self {
        Self {
            open: false,
            tab: PrefsTab::Shortcuts,
            capturing: None,
            update_rx: None,
            update_progress: 0.0,
            update_message: String::new(),
            updating: false,
            cache_size: 0,
            cache_checked_at: -10.0,
            cache_message: String::new(),
            clear_confirm: false,
        }
    }
}

/// Polls the FFmpeg download thread. Call once per frame, even when the
/// Preferences window is closed.
pub fn poll_download(
    ctx: &egui::Context,
    state: &mut PrefsState,
    config: &mut Config,
    detection: &mut Detection,
) -> bool {
    let mut dirty = false;

    if let Some(rx) = state.update_rx.take() {
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(DownloadMsg::Progress { fraction, message }) => {
                    state.update_progress = fraction;
                    state.update_message = message;
                }
                Ok(DownloadMsg::Done { path, version }) => {
                    config.ffmpeg.mode = FfmpegMode::Custom;
                    config.ffmpeg.custom_path = path.clone();
                    config.ffmpeg.detected_path = path.clone();
                    config.ffmpeg.detected_version = version.clone();
                    *detection = Detection {
                        binary: path,
                        version: Some(version),
                        error: None,
                    };
                    state.update_progress = 1.0;
                    state.update_message = "FFmpeg atualizado com sucesso.".to_string();
                    state.updating = false;
                    finished = true;
                    dirty = true;
                }
                Ok(DownloadMsg::Failed(error)) => {
                    state.update_message = format!("Update failed: {error}");
                    state.updating = false;
                    finished = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if state.updating {
                        state.updating = false;
                        state.update_message = "O atualizador parou inesperadamente.".to_string();
                    }
                    finished = true;
                    break;
                }
            }
        }
        if !finished {
            state.update_rx = Some(rx);
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    dirty
}

/// Draws the Preferences window. Returns `true` when `config` changed.
pub fn show(
    ctx: &egui::Context,
    state: &mut PrefsState,
    config: &mut Config,
    detection: &mut Detection,
) -> bool {
    let mut dirty = false;

    if !state.open {
        return dirty;
    }

    // ---- Keyboard capture --------------------------------------------------
    if let Some(action) = state.capturing.clone() {
        let mut captured: Option<String> = None;
        let mut cancelled = false;

        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    if *key == egui::Key::Escape {
                        cancelled = true;
                    } else {
                        captured = Some(shortcuts::format(*key, *modifiers));
                    }
                }
            }
        });

        if cancelled {
            state.capturing = None;
        } else if let Some(binding) = captured {
            config.shortcuts.insert(action, binding);
            state.capturing = None;
            dirty = true;
        } else {
            ctx.request_repaint();
        }
    }

    let mut open = state.open;
    egui::Window::new("Preferences")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([640.0, 500.0])
        .min_size([540.0, 400.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for tab in PrefsTab::ALL {
                    if ui
                        .selectable_label(state.tab == tab, tab.label())
                        .clicked()
                    {
                        state.tab = tab;
                    }
                }
            });
            ui.separator();

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match state.tab {
                    PrefsTab::Shortcuts => {
                        if shortcuts_tab(ui, state, config) {
                            dirty = true;
                        }
                    }
                    PrefsTab::Cache => {
                        if cache_tab(ui, ctx, state, config) {
                            dirty = true;
                        }
                    }
                    PrefsTab::Spectrogram => {
                        if spectrogram_tab(ui, config) {
                            dirty = true;
                        }
                    }
                    PrefsTab::Ffmpeg => {
                        if ffmpeg_tab(ui, state, config, detection) {
                            dirty = true;
                        }
                    }
                });

            ui.separator();
            ui.label(
                RichText::new(format!(
                    "Settings are saved automatically to {}",
                    config::config_path().display()
                ))
                .small()
                .color(theme::TEXT_WEAK),
            );
        });
    state.open = open;

    dirty
}

fn shortcuts_tab(ui: &mut Ui, state: &mut PrefsState, config: &mut Config) -> bool {
    let mut dirty = false;

    ui.label("Clique em um atalho e pressione a nova combinação de teclas. Pressione Esc para cancelar.");
    ui.add_space(4.0);

    egui::Grid::new("shortcuts_grid")
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 5.0])
        .show(ui, |ui| {
            for (action, label) in config::ACTIONS {
                ui.label(*label);

                let binding = config.shortcuts.get(*action).cloned().unwrap_or_default();
                let capturing = state.capturing.as_deref() == Some(*action);
                let text = if capturing { "Press keys...".to_string() } else { binding };

                let button = egui::Button::new(text).min_size(egui::vec2(150.0, 20.0));
                if ui.add(button).clicked() {
                    state.capturing = Some((*action).to_string());
                }
                ui.end_row();
            }
        });

    ui.add_space(8.0);
    if ui.button("Reset all to defaults").clicked() {
        config.shortcuts = config::default_shortcuts();
        state.capturing = None;
        dirty = true;
    }

    dirty
}

fn cache_tab(ui: &mut Ui, ctx: &egui::Context, state: &mut PrefsState, config: &mut Config) -> bool {
    let mut dirty = false;

    ui.label("Pasta de cache (PCM decodificado e arquivos de peaks):");
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(RichText::new(&config.cache_dir).monospace())
                .truncate(),
        );
    });
    ui.horizontal(|ui| {
        if ui.button("Browse...").clicked() {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Choose the cache folder")
                .pick_folder()
            {
                config.cache_dir = folder.to_string_lossy().to_string();
                state.cache_checked_at = -10.0;
                dirty = true;
            }
        }
        if ui.button("Refresh size").clicked() {
            state.cache_checked_at = -10.0;
        }
    });

    let now = ctx.input(|i| i.time);
    if now - state.cache_checked_at > 2.0 {
        state.cache_size = config::dir_size(Path::new(&config.cache_dir));
        state.cache_checked_at = now;
    }

    ui.add_space(6.0);
    ui.label(format!(
        "Disk space used: {} ({})",
        config::human_size(state.cache_size),
        state.cache_size
    ));

    ui.add_space(6.0);
    if ui
        .checkbox(&mut config.clear_cache_on_exit, "Clear cache on exit")
        .changed()
    {
        dirty = true;
    }

    ui.add_space(6.0);
    if !state.clear_confirm {
        if ui.button("Clear Cache Now").clicked() {
            state.clear_confirm = true;
        }
    } else {
        ui.horizontal(|ui| {
            ui.label("Delete every cached file now?");
            if ui.button("Yes, clear").clicked() {
                match config::clear_dir(Path::new(&config.cache_dir)) {
                    Ok(()) => {
                        state.cache_message = "Cache limpo.".to_string();
                        state.cache_size = 0;
                    }
                    Err(error) => state.cache_message = error,
                }
                state.clear_confirm = false;
            }
            if ui.button("Cancel").clicked() {
                state.clear_confirm = false;
            }
        });
    }

    if !state.cache_message.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(&state.cache_message).color(theme::TEXT_WEAK));
    }

    dirty
}

fn spectrogram_tab(ui: &mut Ui, config: &mut Config) -> bool {
    let mut dirty = false;
    let spec = &mut config.spectrogram;

    ui.label("Used by the spectrogram view (rendering arrives in Stage 4).");
    ui.add_space(6.0);

    egui::Grid::new("spectrogram_grid")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("FFT window size");
            egui::ComboBox::from_id_salt("fft_size_combo")
                .width(110.0)
                .selected_text(spec.fft_size.to_string())
                .show_ui(ui, |ui| {
                    for size in FFT_SIZES {
                        if ui
                            .selectable_value(&mut spec.fft_size, size, size.to_string())
                            .clicked()
                        {
                            dirty = true;
                        }
                    }
                });
            ui.end_row();

            ui.label("Window type");
            egui::ComboBox::from_id_salt("fft_window_combo")
                .width(140.0)
                .selected_text(spec.window.label())
                .show_ui(ui, |ui| {
                    for window in FftWindow::ALL {
                        if ui
                            .selectable_value(&mut spec.window, window, window.label())
                            .clicked()
                        {
                            dirty = true;
                        }
                    }
                });
            ui.end_row();

            ui.label("Frequency scale");
            egui::ComboBox::from_id_salt("freq_scale_combo")
                .width(140.0)
                .selected_text(spec.scale.label())
                .show_ui(ui, |ui| {
                    for scale in FreqScale::ALL {
                        if ui
                            .selectable_value(&mut spec.scale, scale, scale.label())
                            .clicked()
                        {
                            dirty = true;
                        }
                    }
                });
            ui.end_row();

            ui.label("Gain (dB)");
            if ui
                .add(egui::DragValue::new(&mut spec.gain_db).range(-80.0..=20.0).speed(0.5).suffix(" dB"))
                .changed()
            {
                dirty = true;
            }
            ui.end_row();

            ui.label("Range (dB)");
            if ui
                .add(egui::DragValue::new(&mut spec.range_db).range(20.0..=160.0).speed(1.0).suffix(" dB"))
                .changed()
            {
                dirty = true;
            }
            ui.end_row();

            ui.label("Color scheme");
            egui::ComboBox::from_id_salt("color_scheme_combo")
                .width(160.0)
                .selected_text(spec.color_scheme.label())
                .show_ui(ui, |ui| {
                    for scheme in ColorScheme::ALL {
                        if ui
                            .selectable_value(&mut spec.color_scheme, scheme, scheme.label())
                            .clicked()
                        {
                            dirty = true;
                        }
                    }
                });
            ui.end_row();
        });

    ui.add_space(10.0);
    ui.label(
        RichText::new(
            "Tip: the classic Audacity LUT goes from light gray (silence) through blue, \
             purple and red up to white (peaks).",
        )
        .small()
        .color(theme::TEXT_WEAK),
    );

    dirty
}

fn ffmpeg_tab(
    ui: &mut Ui,
    state: &mut PrefsState,
    config: &mut Config,
    detection: &mut Detection,
) -> bool {
    let mut dirty = false;

    ui.label(RichText::new("Detected FFmpeg").strong());
    match (&detection.version, &detection.error) {
        (Some(version), _) => {
            ui.label(RichText::new(version).monospace());
        }
        (None, Some(error)) => {
            ui.colored_label(theme::ERROR, error.clone());
        }
        _ => {
            ui.label("FFmpeg was not found.");
        }
    }
    ui.label(
        RichText::new(format!("Binary: {}", detection.binary))
            .monospace()
            .small(),
    );

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);

    let previous_mode = config.ffmpeg.mode;
    ui.radio_value(
        &mut config.ffmpeg.mode,
        FfmpegMode::System,
        "Use the FFmpeg found in the system PATH",
    );
    ui.radio_value(
        &mut config.ffmpeg.mode,
        FfmpegMode::Custom,
        "Use a custom FFmpeg binary",
    );

    ui.horizontal(|ui| {
        let enabled = config.ffmpeg.mode == FfmpegMode::Custom;
        ui.add_enabled(
            enabled,
            egui::TextEdit::singleline(&mut config.ffmpeg.custom_path)
                .desired_width(360.0)
                .hint_text("C:\\path\\to\\ffmpeg.exe"),
        );
        if ui.add_enabled(enabled, egui::Button::new("Browse...")).clicked() {
            if let Some(file) = rfd::FileDialog::new()
                .set_title("Select the FFmpeg binary")
                .pick_file()
            {
                config.ffmpeg.custom_path = file.to_string_lossy().to_string();
                dirty = true;
            }
        }
    });

    if config.ffmpeg.mode != previous_mode {
        dirty = true;
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Re-detect").clicked() {
            *detection = ffmpeg::detect(&config.ffmpeg);
            config.ffmpeg.detected_path = detection.binary.clone();
            config.ffmpeg.detected_version =
                detection.version.clone().unwrap_or_default();
            dirty = true;
        }

        let update_button = egui::Button::new("Check & Update FFmpeg");
        if ui.add_enabled(!state.updating, update_button).clicked() {
            state.update_rx = Some(ffmpeg::start_update(config::app_dir()));
            state.updating = true;
            state.update_progress = 0.0;
            state.update_message = "Starting download...".to_string();
        }
    });

    if state.updating || state.update_progress > 0.0 {
        ui.add_space(6.0);
        ui.add(
            egui::ProgressBar::new(state.update_progress.clamp(0.0, 1.0))
                .show_percentage()
                .desired_width(380.0),
        );
        ui.label(&state.update_message);
    } else if !state.update_message.is_empty() {
        ui.add_space(6.0);
        ui.label(&state.update_message);
    }

    ui.add_space(10.0);
    ui.label(
        RichText::new(
            "The updater downloads the latest official static build (~100 MB) into the \
             application folder and switches the custom binary path automatically. \
             A working internet connection is required.",
        )
        .small()
        .color(theme::TEXT_WEAK),
    );

    dirty
}
