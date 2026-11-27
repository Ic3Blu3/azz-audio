//! Main application: menus, toolbars, timeline, footer and Preferences wiring.

use std::path::Path;

use egui::{Key, RichText, Ui};

use bytemuck;
use crate::cache::{self, ImportMsg};
use crate::config::{self, Config};
use crate::ffmpeg::{self, Detection};
use crate::footer::{self, FooterState};
use crate::icons::{self, Icon};
use crate::prefs::{self, PrefsState};
use crate::project::{self, Project};
use crate::shortcuts;
use crate::theme;
use crate::timeline::{self, TimelineState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTool {
    Selection,
    Envelope,
    Draw,
    MultiTool,
    Zoom,
    TimeShift,
}

#[derive(Clone)]
struct PlaybackHandle {
    buffer: std::sync::Arc<Vec<f32>>,
    position: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    sample_rate: u32,
}

pub struct AzzAudioApp {
    config: Config,
    dirty: bool,
    prefs: PrefsState,
    ffmpeg: Detection,
    footer: FooterState,
    timeline: TimelineState,
    project: Project,
    history_undo: Vec<Vec<crate::project::Track>>,
    history_redo: Vec<Vec<crate::project::Track>>,
    clipboard: Vec<crate::project::Clip>,
    playing: bool,
    playback: Option<(PlaybackHandle, cpal::Stream)>,
    last_time: f64,
    status: String,
    tool: EditTool,
    about_open: bool,
    import_rx: Option<std::sync::mpsc::Receiver<ImportMsg>>,
    importing: bool,
    import_progress: f32,
    import_message: String,
}

impl AzzAudioApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let config = config::load();
        let ffmpeg = ffmpeg::detect(&config.ffmpeg);
        let timeline = TimelineState::new(config.project_rate);
        let project = Project::new(config.project_rate);

        Self {
            config,
            dirty: false,
            prefs: PrefsState::default(),
            ffmpeg,
            footer: FooterState::default(),
            timeline,
            project,
            history_undo: Vec::new(),
            history_redo: Vec::new(),
            clipboard: Vec::new(),
            playing: false,
            playback: None,
            last_time: 0.0,
            status: "Pronto. Importe um áudio para ver a forma de onda.".to_string(),
            tool: EditTool::Selection,
            about_open: false,
            import_rx: None,
            importing: false,
            import_progress: 0.0,
            import_message: String::new(),
        }
    }

    fn export_audio(&mut self) {
        let Some(out_path) = rfd::FileDialog::new()
            .set_title("Exportar Áudio")
            .add_filter("FLAC", &["flac"])
            .add_filter("Opus", &["opus"])
            .add_filter("AAC", &["aac", "m4a"])
            .add_filter("WAV", &["wav"])
            .save_file()
        else {
            return;
        };
        // Render mix to temp PCM.
        let mut mix = vec![0.0f32; self.timeline.project_len.max(0) as usize];
        for src in &mut self.project.sources {
            src.load_media();
        }
        for track in &self.project.tracks {
            for clip in &track.clips {
                if let Some(src) = self.project.source(clip.source_id) {
                    let pcm = src.pcm_samples();
                    for i in 0..clip.length as usize {
                        let src_idx = (clip.source_offset as usize) + i;
                        let t_idx = (clip.timeline_start as usize) + i;
                        if src_idx < pcm.len() && t_idx < mix.len() {
                            mix[t_idx] += pcm[src_idx];
                        }
                    }
                }
            }
        }
        let tmp_pcm = std::env::temp_dir().join("azz_export.pcm");
        if let Ok(mut f) = std::fs::File::create(&tmp_pcm) {
            use std::io::Write;
            let bytes: &[u8] = bytemuck::cast_slice(&mix);
            let _ = f.write_all(bytes);
        }
        let ext = out_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("wav")
            .to_lowercase();
        let mut cmd = std::process::Command::new(&self.ffmpeg.binary);
        cmd.arg("-y")
            .arg("-f").arg("f32le")
            .arg("-ar").arg(self.config.project_rate.to_string())
            .arg("-ac").arg("1")
            .arg("-i").arg(&tmp_pcm);
        match ext.as_str() {
            "flac" => { cmd.arg("-c:a").arg("flac"); }
            "opus" => { cmd.arg("-c:a").arg("libopus").arg("-b:a").arg("128k"); }
            "aac" | "m4a" => { cmd.arg("-c:a").arg("aac").arg("-b:a").arg("192k"); }
            _ => { cmd.arg("-c:a").arg("pcm_s16le"); }
        }
        cmd.arg(&out_path);
        crate::ffmpeg::hide_console(&mut cmd);
        match cmd.output() {
            Ok(o) if o.status.success() => self.set_status(format!("Exportado: {}", out_path.display())),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                self.set_status(format!("Falha na exportação: {}", err.lines().last().unwrap_or("erro")));
            }
            Err(e) => self.set_status(format!("Falha: {e}")),
        }
        let _ = std::fs::remove_file(&tmp_pcm);
    }

    // -- Transport helpers ---------------------------------------------------

    fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    fn toggle_play(&mut self) {
        if self.playing {
            self.playing = false;
            self.playback = None;
            self.set_status("Pausado.");
            return;
        }
        if self.timeline.playhead >= self.timeline.project_len {
            self.timeline.playhead = 0;
        }
        // Build mix buffer.
        let mut mix = vec![0.0f32; self.timeline.project_len.max(0) as usize];
        for src in &mut self.project.sources {
            src.load_media();
        }
        for track in &self.project.tracks {
            for clip in &track.clips {
                if let Some(src) = self.project.source(clip.source_id) {
                    let pcm = src.pcm_samples();
                    for i in 0..clip.length as usize {
                        let src_idx = (clip.source_offset as usize) + i;
                        let t_idx = (clip.timeline_start as usize) + i;
                        if src_idx < pcm.len() && t_idx < mix.len() {
                            mix[t_idx] += pcm[src_idx];
                        }
                    }
                }
            }
        }
        // Start cpal stream.
        let handle = PlaybackHandle {
            buffer: std::sync::Arc::new(mix),
            position: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(
                self.timeline.playhead.max(0) as usize,
            )),
            sample_rate: self.config.project_rate,
        };
        let stream = start_cpal_stream(&handle);
        if stream.is_some() {
            self.playback = Some((handle, stream.unwrap()));
            self.playing = true;
            self.set_status("Reproduzindo.");
        } else {
            self.set_status("Não foi possível iniciar o áudio (dispositivo padrão indisponível).");
        }
    }

    fn stop(&mut self) {
        self.playing = false;
        self.playback = None;
        self.timeline.playhead = 0;
        self.set_status("Parado.");
    }

    fn new_project(&mut self) {
        self.playing = false;
        self.timeline = TimelineState::new(self.config.project_rate);
        self.project = Project::new(self.config.project_rate);
        self.history_undo.clear();
        self.history_redo.clear();
        self.set_status("Novo projeto vazio.");
    }

    // -- Edit history --------------------------------------------------------
    fn snapshot(&mut self) {
        self.history_undo.push(self.project.tracks.clone());
        if self.history_undo.len() > 100 {
            self.history_undo.remove(0);
        }
        self.history_redo.clear();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.history_undo.pop() {
            self.history_redo.push(self.project.tracks.clone());
            self.project.tracks = prev;
            self.set_status("Desfazer.");
        } else {
            self.set_status("Nada para desfazer.");
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.history_redo.pop() {
            self.history_undo.push(self.project.tracks.clone());
            self.project.tracks = next;
            self.set_status("Refazer.");
        } else {
            self.set_status("Nada para refazer.");
        }
    }

    // -- Editing operations --------------------------------------------------
    fn split_at_cursor(&mut self) {
        let cursor = self.timeline.playhead;
        self.snapshot();
        let mut changed = false;
        for track in &mut self.project.tracks {
            let mut new_clips = Vec::new();
            for clip in track.clips.drain(..) {
                let end = clip.timeline_start + clip.length;
                if cursor > clip.timeline_start && cursor < end {
                    let left_len = cursor - clip.timeline_start;
                    let right_len = end - cursor;
                    let right_offset = clip.source_offset + left_len;
                    new_clips.push(clip.clone());
                    // fix lengths
                    let mut left = clip;
                    left.length = left_len;
                    new_clips.pop();
                    new_clips.push(left);
                    new_clips.push(crate::project::Clip {
                        source_id: clip.source_id,
                        timeline_start: cursor,
                        source_offset: right_offset,
                        length: right_len,
                        speed_ratio: clip.speed_ratio,
                    });
                    changed = true;
                } else {
                    new_clips.push(clip);
                }
            }
            track.clips = new_clips;
        }
        if !changed {
            // revert snapshot
            self.history_undo.pop();
        } else {
            self.set_status("Dividido no cursor.");
        }
    }

    fn cut_selection(&mut self) {
        if !self.timeline.has_selection {
            self.set_status("Selecione um trecho para cortar.");
            return;
        }
        let (sel_a, sel_b) = self.timeline.selection();
        let sel_len = sel_b - sel_a;
        // clipboard: collect segments
        self.clipboard.clear();
        self.snapshot();
        for track in &mut self.project.tracks {
            let mut new_clips = Vec::new();
            for clip in track.clips.drain(..) {
                let c_start = clip.timeline_start;
                let c_end = c_start + clip.length;
                if c_end <= sel_a || c_start >= sel_b {
                    // shift left if after selection
                    let mut c = clip;
                    if c_start >= sel_b {
                        c.timeline_start -= sel_len;
                    }
                    new_clips.push(c);
                    continue;
                }
                // partial left
                if c_start < sel_a && c_end > sel_a {
                    let left_len = sel_a - c_start;
                    let mut c = clip.clone();
                    c.length = left_len;
                    new_clips.push(c);
                }
                // clipboard segment
                let seg_start = c_start.max(sel_a);
                let seg_end = c_end.min(sel_b);
                if seg_end > seg_start {
                    let src_off = clip.source_offset + (seg_start - c_start);
                    self.clipboard.push(crate::project::Clip {
                        source_id: clip.source_id,
                        timeline_start: seg_start - sel_a,
                        source_offset: src_off,
                        length: seg_end - seg_start,
                        speed_ratio: clip.speed_ratio,
                    });
                }
                // partial right shifted
                if c_end > sel_b {
                    let right_len = c_end - sel_b;
                    let src_off = clip.source_offset + (sel_b - c_start);
                    new_clips.push(crate::project::Clip {
                        source_id: clip.source_id,
                        timeline_start: sel_b - sel_len, // shifted left
                        source_offset: src_off,
                        length: right_len,
                        speed_ratio: clip.speed_ratio,
                    });
                }
            }
            track.clips = new_clips;
        }
        self.timeline.has_selection = false;
        self.set_status("Cortado.");
    }

    fn copy_selection(&mut self) {
        if !self.timeline.has_selection {
            self.set_status("Selecione um trecho para copiar.");
            return;
        }
        let (sel_a, sel_b) = self.timeline.selection();
        self.clipboard.clear();
        for track in &self.project.tracks {
            for clip in &track.clips {
                let c_start = clip.timeline_start;
                let c_end = c_start + clip.length;
                let seg_start = c_start.max(sel_a);
                let seg_end = c_end.min(sel_b);
                if seg_end > seg_start {
                    let src_off = clip.source_offset + (seg_start - c_start);
                    self.clipboard.push(crate::project::Clip {
                        source_id: clip.source_id,
                        timeline_start: seg_start - sel_a,
                        source_offset: src_off,
                        length: seg_end - seg_start,
                        speed_ratio: clip.speed_ratio,
                    });
                }
            }
        }
        self.set_status("Copiado.");
    }

    fn paste(&mut self) {
        if self.clipboard.is_empty() {
            self.set_status("Área de transferência vazia.");
            return;
        }
        self.snapshot();
        let paste_at = self.timeline.playhead;
        // paste into first track (or create? use first track)
        if self.project.tracks.is_empty() {
            self.set_status("Nenhuma faixa para colar.");
            self.history_undo.pop();
            return;
        }
        let clips_to_paste: Vec<crate::project::Clip> = self
            .clipboard
            .iter()
            .map(|c| crate::project::Clip {
                source_id: c.source_id,
                timeline_start: c.timeline_start + paste_at,
                source_offset: c.source_offset,
                length: c.length,
                speed_ratio: c.speed_ratio,
            })
            .collect();
        // shift existing clips after paste point? Audacity inserts (overwrites) maybe. We'll shift.
        let max_paste_len = clips_to_paste.iter().map(|c| c.length).sum::<i64>().max(1);
        for track in &mut self.project.tracks {
            for clip in &mut track.clips {
                if clip.timeline_start >= paste_at {
                    clip.timeline_start += max_paste_len;
                }
            }
            // only paste into first track for simplicity
        }
        if let Some(track) = self.project.tracks.first_mut() {
            track.clips.extend(clips_to_paste);
        }
        self.set_status("Colado.");
    }

    fn delete_selection(&mut self) {
        if !self.timeline.has_selection {
            self.set_status("Selecione um trecho para excluir.");
            return;
        }
        let (sel_a, sel_b) = self.timeline.selection();
        let sel_len = sel_b - sel_a;
        self.snapshot();
        for track in &mut self.project.tracks {
            let mut new_clips = Vec::new();
            for clip in track.clips.drain(..) {
                let c_start = clip.timeline_start;
                let c_end = c_start + clip.length;
                if c_end <= sel_a || c_start >= sel_b {
                    let mut c = clip;
                    if c_start >= sel_b {
                        c.timeline_start -= sel_len;
                    }
                    new_clips.push(c);
                    continue;
                }
                if c_start < sel_a {
                    let mut c = clip.clone();
                    c.length = (sel_a - c_start).min(c.length);
                    new_clips.push(c);
                }
                if c_end > sel_b {
                    let src_off = clip.source_offset + (sel_b - c_start).max(0);
                    new_clips.push(crate::project::Clip {
                        source_id: clip.source_id,
                        timeline_start: (sel_b - sel_len).max(0),
                        source_offset: src_off,
                        length: c_end - sel_b,
                        speed_ratio: clip.speed_ratio,
                    });
                }
            }
            track.clips = new_clips;
        }
        self.timeline.has_selection = false;
        self.set_status("Excluído.");
    }

    fn zoom(&mut self, factor: f64) {
        let width = self.timeline.last_view_width.max(60.0);
        let anchor_sample =
            self.timeline.scroll_samples + width as f64 * 0.5 * self.timeline.samples_per_pixel;
        self.timeline
            .zoom_by(factor, anchor_sample, width * 0.5, 0.0);
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let dt = if self.last_time > 0.0 {
            (now - self.last_time).clamp(0.0, 0.1)
        } else {
            0.0
        };
        self.last_time = now;

        if self.playing {
            if let Some((handle, _)) = &self.playback {
                let pos = handle.position.load(std::sync::atomic::Ordering::Relaxed) as f64
                    / (handle.sample_rate as f64 / self.config.project_rate as f64).max(1.0);
                // position stored in output frames; convert back
                let out_rate = handle.sample_rate as f64;
                let ratio = out_rate / self.config.project_rate as f64;
                let proj_pos = (handle.position.load(std::sync::atomic::Ordering::Relaxed) as f64 / ratio) as i64;
                self.timeline.playhead = proj_pos.min(self.timeline.project_len);
                let _ = pos;
            }
            if self.timeline.playhead >= self.timeline.project_len {
                self.playing = false;
                self.playback = None;
                self.set_status("Fim do projeto.");
            }
            ctx.request_repaint();
        }
    }

    // -- Keyboard ------------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused()).is_some() {
            return; // an editable widget owns the keyboard
        }

        let events = ctx.input(|i| i.events.clone());
        let bindings = self.config.shortcuts.clone();

        for event in events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                continue;
            };

            if key == Key::Escape {
                if self.prefs.open {
                    self.prefs.open = false;
                }
                continue;
            }
            if key == Key::Home {
                self.timeline.playhead = 0;
                continue;
            }
            if key == Key::End {
                self.timeline.playhead = self.timeline.project_len;
                continue;
            }

            for (action, binding) in &bindings {
                if !shortcuts::matches(binding, key, modifiers) {
                    continue;
                }
                match action.as_str() {
                    "play_pause" => self.toggle_play(),
                    "stop" => self.stop(),
                    "zoom_in" => self.zoom(1.0 / 1.5),
                    "zoom_out" => self.zoom(1.5),
                    "zoom_fit" => self.timeline.zoom_fit(self.timeline.last_view_width),
                    "preferences" => self.prefs.open = true,
                    "spectrogram" => self.set_status(
                        "O espectrograma é renderizado na Etapa 4 (configurações já estão em Preferências).",
                    ),
                    "split" => self.split_at_cursor(),
                    "cut" => self.cut_selection(),
                    "copy" => self.copy_selection(),
                    "paste" => self.paste(),
                    "undo" => self.undo(),
                    "redo" => self.redo(),
                    _ => {}
                }
                break;
            }
        }
    }

    // -- Menu bar ------------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Arquivo", |ui| {
                if ui.button("Novo Projeto").clicked() {
                    self.new_project();
                    ui.close();
                }
                ui.add_enabled(false, egui::Button::new("Open Project..."))
                    .on_disabled_hover_text("Arquivos de projeto chegam na Etapa 3.");
                if ui.button("Exportar Áudio...").clicked() {
                    self.export_audio();
                    ui.close();
                }
                if ui.button("Importar Áudio...").clicked() {
                    if let Some(files) = rfd::FileDialog::new()
                        .add_filter(
                            "Audio",
                            &["wav", "mp3", "flac", "ogg", "m4a", "aac", "opus", "wma", "aiff"],
                        )
                        .set_title("Import Audio")
                        .pick_files()
                    {
                        if !files.is_empty() {
                            self.importing = true;
                            self.import_progress = 0.0;
                            self.import_message = "Iniciando importação...".to_string();
                            self.import_rx = Some(cache::start_import(
                                self.ffmpeg.binary.clone(),
                                std::path::PathBuf::from(&self.config.cache_dir),
                                self.config.project_rate,
                                files,
                            ));
                            self.set_status("Importing audio...");
                        }
                    }
                    ui.close();
                }
                ui.add_enabled(false, egui::Button::new("Export Audio..."))
                    .on_disabled_hover_text("Exportação FFmpeg chega na Etapa 6.");
                ui.separator();
                if ui.button("Preferências...").clicked() {
                    self.prefs.open = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Sair").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    ui.close();
                }
            });

            ui.menu_button("Editar", |ui| {
                if ui.button("Desfazer    Ctrl+Z").clicked() { self.undo(); ui.close(); }
                if ui.button("Refazer    Ctrl+Y").clicked() { self.redo(); ui.close(); }
                ui.separator();
                if ui.button("Cortar    Ctrl+X").clicked() { self.cut_selection(); ui.close(); }
                if ui.button("Copiar    Ctrl+C").clicked() { self.copy_selection(); ui.close(); }
                if ui.button("Colar    Ctrl+V").clicked() { self.paste(); ui.close(); }
                if ui.button("Excluir").clicked() { self.delete_selection(); ui.close(); }
                if ui.button("Dividir no Cursor    Ctrl+I").clicked() { self.split_at_cursor(); ui.close(); }
                ui.separator();
                if ui.button("Preferências...").clicked() {
                    self.prefs.open = true;
                    ui.close();
                }
            });

            ui.menu_button("Selecionar", |ui| {
                if ui.button("Tudo").clicked() {
                    self.timeline.set_selection(0, self.timeline.project_len);
                    ui.close();
                }
                if ui.button("Nenhum").clicked() {
                    self.timeline.has_selection = false;
                    self.timeline.selection_start = 0;
                    self.timeline.selection_end = 0;
                    ui.close();
                }
                ui.separator();
                for option in config::SnapTo::ALL {
                    if ui
                        .radio(self.config.snap_to == option, option.label())
                        .clicked()
                    {
                        self.config.snap_to = option;
                        self.dirty = true;
                        ui.close();
                    }
                }
            });

            ui.menu_button("Exibir", |ui| {
                if ui.button("Zoom In    Ctrl+1").clicked() {
                    self.zoom(1.0 / 1.5);
                    ui.close();
                }
                if ui.button("Zoom Out    Ctrl+3").clicked() {
                    self.zoom(1.5);
                    ui.close();
                }
                if ui.button("Zoom to Fit    Ctrl+F").clicked() {
                    self.timeline.zoom_fit(self.timeline.last_view_width);
                    ui.close();
                }
                ui.separator();
                if ui
                    .checkbox(&mut self.config.show_spectrogram, "Espectrograma")
                    .changed()
                {
                    self.dirty = true;
                }
            });

            ui.menu_button("Transporte", |ui| {
                if ui.button("Play / Pause    Space").clicked() {
                    self.toggle_play();
                    ui.close();
                }
                if ui.button("Stop    S").clicked() {
                    self.stop();
                    ui.close();
                }
                ui.separator();
                if ui.button("Ir para o Início").clicked() {
                    self.timeline.playhead = 0;
                    ui.close();
                }
                if ui.button("Ir para o Fim").clicked() {
                    self.timeline.playhead = self.timeline.project_len;
                    ui.close();
                }
                ui.separator();
                ui.add_enabled(false, egui::Button::new("Loop Play"))
                    .on_disabled_hover_text("Loop playback arrives in Stage 5.");
            });

            ui.menu_button("Faixas", |ui| {
                ui.add_enabled(false, egui::Button::new("Add New Stereo Track"))
                    .on_disabled_hover_text("Motor de faixas chega na Etapa 2.");
                ui.add_enabled(false, egui::Button::new("Add New Mono Track"))
                    .on_disabled_hover_text("Motor de faixas chega na Etapa 2.");
                ui.separator();
                ui.add_enabled(false, egui::Button::new("Remove Track"))
                    .on_disabled_hover_text("Motor de faixas chega na Etapa 2.");
            });

            ui.menu_button("Gerar", |ui| {
                ui.add_enabled(false, egui::Button::new("Tone..."))
                    .on_disabled_hover_text("Generators arrive in Stage 5.");
                ui.add_enabled(false, egui::Button::new("Silence..."))
                    .on_disabled_hover_text("Generators arrive in Stage 5.");
            });

            ui.menu_button("Efeito", |ui| {
                ui.add_enabled(false, egui::Button::new("Amplify..."))
                    .on_disabled_hover_text("Effects arrive after Stage 5.");
            });

            ui.menu_button("Analisar", |ui| {
                ui.add_enabled(false, egui::Button::new("Plot Spectrum..."))
                    .on_disabled_hover_text("Analysis arrives with the STFT engine (Stage 4).");
            });

            ui.menu_button("Ferramentas", |ui| {
                if ui.button("Speed / FPS Converter...").clicked() {
                    self.set_status("The Speed / FPS converter lands in Stage 6.");
                    ui.close();
                }
            });

            ui.menu_button("Ajuda", |ui| {
                if ui.button("Sobre o Azz Audio").clicked() {
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }

    // -- Toolbars ------------------------------------------------------------

    fn transport_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if icons::icon_button(
                ui,
                Icon::SkipStart,
                theme::TEXT,
                true,
                false,
                "Ir para o Início (Home)",
            )
            .clicked()
            {
                self.timeline.playhead = 0;
            }

            let (icon, color, tooltip) = if self.playing {
                (Icon::Pause, theme::PAUSE_BLUE, "Pause (Space)")
            } else {
                (Icon::Play, theme::PLAY_GREEN, "Play (Space)")
            };
            if icons::icon_button(ui, icon, color, true, self.playing, tooltip).clicked() {
                self.toggle_play();
            }

            if icons::icon_button(ui, Icon::Stop, theme::STOP_ORANGE, true, false, "Stop (S)").clicked()
            {
                self.stop();
            }

            if icons::icon_button(
                ui,
                Icon::SkipEnd,
                theme::TEXT,
                true,
                false,
                "Ir para o Fim (End)",
            )
            .clicked()
            {
                self.timeline.playhead = self.timeline.project_len;
            }

            ui.separator();

            icons::icon_button(
                ui,
                Icon::Record,
                theme::RECORD_RED,
                false,
                false,
                "Gravar - disponível na Etapa 5",
            );
            icons::icon_button(
                ui,
                Icon::Loop,
                theme::TEXT,
                false,
                false,
                "Reprodução em Loop - disponível na Etapa 5",
            );

            ui.separator();

            ui.label(
                RichText::new(format!(
                    "{}",
                    self.config
                        .time_format
                        .text(self.timeline.playhead, self.config.project_rate)
                ))
                .monospace()
                .color(theme::TEXT),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Project rate: {} Hz", self.config.project_rate))
                        .small()
                        .color(theme::TEXT_WEAK),
                );
            });
        });
    }

    fn tools_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let tools = [
                (EditTool::Selection, Icon::SelectTool, true, "Selection Tool (I)"),
                (EditTool::Envelope, Icon::Envelope, false, "Envelope Tool (Stage 3)"),
                (EditTool::Draw, Icon::Draw, false, "Draw Tool (Stage 3)"),
                (EditTool::MultiTool, Icon::MultiTool, true, "Multi-Tool"),
                (EditTool::Zoom, Icon::ZoomIn, true, "Zoom Tool"),
                (EditTool::TimeShift, Icon::TimeShift, false, "Time Shift Tool (Stage 3)"),
            ];
            for (tool, icon, enabled, tooltip) in tools {
                let active = self.tool == tool;
                if icons::icon_button(ui, icon, theme::TEXT, enabled, active, tooltip).clicked() {
                    self.tool = tool;
                }
            }

            ui.separator();

            for (icon, tooltip) in [
                (Icon::Cut, "Cut (Ctrl+X) - Stage 3"),
                (Icon::Copy, "Copy (Ctrl+C) - Stage 3"),
                (Icon::Paste, "Paste (Ctrl+V) - Stage 3"),
                (Icon::Split, "Split at Cursor (Ctrl+I) - Stage 3"),
                (Icon::Trim, "Trim - Stage 3"),
                (Icon::Silence, "Silence - Stage 5"),
                (Icon::Undo, "Undo (Ctrl+Z) - Stage 3"),
                (Icon::Redo, "Redo (Ctrl+Y) - Stage 3"),
            ] {
                icons::icon_button(ui, icon, theme::TEXT, false, false, tooltip);
            }

            ui.separator();

            if icons::icon_button(ui, Icon::ZoomIn, theme::TEXT, true, false, "Zoom In (Ctrl+1)")
                .clicked()
            {
                self.zoom(1.0 / 1.5);
            }
            if icons::icon_button(ui, Icon::ZoomOut, theme::TEXT, true, false, "Zoom Out (Ctrl+3)")
                .clicked()
            {
                self.zoom(1.5);
            }
            if icons::icon_button(
                ui,
                Icon::ZoomFit,
                theme::TEXT,
                true,
                false,
                "Zoom to Fit (Ctrl+F)",
            )
            .clicked()
            {
                self.timeline.zoom_fit(self.timeline.last_view_width);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("Preferências").min_size(egui::vec2(84.0, 22.0)))
                    .clicked()
                {
                    self.prefs.open = true;
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Azz Audio 0.1")
                    .small()
                    .color(theme::TEXT_WEAK),
            );
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "Length: {}",
                    self.config
                        .time_format
                        .text(self.timeline.project_len, self.config.project_rate)
                ))
                .small()
                .color(theme::TEXT_WEAK),
            );
            ui.separator();
            let spp = self.timeline.samples_per_pixel.max(1.0);
            let samples_per_px = if spp < 1.0 {
                format!("{:.0} px/sample", 1.0 / spp)
            } else {
                format!("{:.0} samples/px", spp)
            };
            ui.label(
                RichText::new(format!("Zoom: {samples_per_px}"))
                    .small()
                    .color(theme::TEXT_WEAK),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(&self.status)
                        .small()
                        .color(theme::TEXT),
                );
            });
        });
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = self.about_open;
        egui::Window::new("About Azz Audio")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.heading("Azz Audio 0.1");
                ui.label("A lightweight, Audacity-style audio editor written in Rust.");
                ui.add_space(6.0);
                ui.label(RichText::new("Roadmap").strong());
                ui.label("- Stage 1: interface shell, theme, footer, Preferences (this build)");
                ui.label("- Stage 2: memmap PCM cache, peak pyramid, waveform rendering");
                ui.label("- Stage 3: non-destructive piece table, cut/split/drag + undo/redo");
                ui.label("- Stage 4: STFT spectrogram with cached GPU tiles");
                ui.label("- Stage 5: cpal playback engine");
                ui.label("- Stage 6: speed/FPS converter and FFmpeg export");
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("Settings: {}", config::config_path().display()))
                        .small()
                        .color(theme::TEXT_WEAK),
                );
            });
        self.about_open = open;
    }
}

impl eframe::App for AzzAudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.tick(&ctx);
        if self.prefs.capturing.is_none() {
            self.handle_shortcuts(&ctx);
        }
        if prefs::poll_download(&ctx, &mut self.prefs, &mut self.config, &mut self.ffmpeg) {
            self.dirty = true;
        }



        // Poll background audio import jobs.
        if let Some(rx) = self.import_rx.take() {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(ImportMsg::Progress { fraction, message, .. }) => {
                        self.import_progress = fraction;
                        self.import_message = message.clone();
                        self.set_status(format!("{message} ({:.0}%)", fraction * 100.0));
                    }
                    Ok(ImportMsg::FileDone { mut source }) => {
                        source.load_media();
                        let src_id = source.id;
                        let name = source.name.clone();
                        self.project.sources.push(source);
                        let mut track = project::Track::new(name);
                        track.clips.push(project::Clip {
                            source_id: src_id,
                            timeline_start: 0,
                            source_offset: 0,
                            length: self
                                .project
                                .sources
                                .last()
                                .map(|s| s.num_samples as i64)
                                .unwrap_or(0),
                            speed_ratio: 1.0,
                        });
                        self.project.tracks.push(track);
                        self.set_status(format!("Áudio importado ({} samples).", src_id));
                    }
                    Ok(ImportMsg::Failed { file, error }) => {
                        self.set_status(format!("Falha ao importar {file}: {error}"));
                    }
                    Ok(ImportMsg::AllDone) => {
                        finished = true;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        self.import_rx = Some(rx);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
            if finished {
                self.importing = false;
                self.import_progress = 1.0;
                self.import_rx = None;
                self.set_status("Import finished.");
            } else if self.import_rx.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }

        // Sync project rate / length.
        if self.config.project_rate != self.project.rate {
            self.project.rate = self.config.project_rate;
        }
        let min_len = self.config.project_rate as i64 * 30;
        let proj_len = self.project.project_len().max(min_len);
        self.timeline.project_len = proj_len;
        if self.playing == false {
            // keep playhead in range
        }
        self.timeline.playhead = self.timeline.playhead.clamp(0, self.timeline.project_len);

        egui::Panel::top("menu_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(4, 2)),
            )
            .show(ui, |ui| self.menu_bar(ui));

        egui::Panel::top("transport_bar")
            .frame(theme::toolbar_frame())
            .show(ui, |ui| self.transport_bar(ui));

        egui::Panel::top("tools_bar")
            .frame(theme::toolbar_frame())
            .show(ui, |ui| self.tools_bar(ui));

        egui::Panel::bottom("status_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(6, 3)),
            )
            .show(ui, |ui| self.status_bar(ui));

        egui::Panel::bottom("footer")
            .frame(theme::footer_frame())
            .show(ui, |ui| {
                if footer::show(ui, &mut self.config, &mut self.footer, &mut self.timeline) {
                    self.dirty = true;
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::TIMELINE_EMPTY)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ui, |ui| {
                let rate = self.config.project_rate;
                timeline::show(ui, &mut self.timeline, &self.config, rate, &mut self.project);
            });

        if prefs::show(&ctx, &mut self.prefs, &mut self.config, &mut self.ffmpeg) {
            self.dirty = true;
        }
        self.about_window(&ctx);

        // Persist settings immediately after any change.
        if self.dirty {
            if let Err(error) = self.config.save() {
                self.set_status(format!("Could not save config.toml: {error}"));
            }
            self.dirty = false;
        }

        // Honour "Clear cache on exit" when the user closes the window.
        if ctx.input(|i| i.viewport().close_requested()) {
            let _ = self.config.save();
            if self.config.clear_cache_on_exit {
                let _ = config::clear_dir(Path::new(&self.config.cache_dir));
            }
        }
    }
}
fn start_cpal_stream(handle: &PlaybackHandle) -> Option<cpal::Stream> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let mut chosen: Option<cpal::SupportedStreamConfig> = None;
    if let Ok(ranges) = device.supported_output_configs() {
        for r in ranges {
            if r.min_sample_rate() <= handle.sample_rate && r.max_sample_rate() >= handle.sample_rate {
                chosen = Some(r.with_sample_rate(handle.sample_rate));
                break;
            }
        }
    }
    let config = match chosen {
        Some(c) => c,
        None => device.default_output_config().ok()?,
    };
    let channels = config.channels() as usize;
    let out_rate = config.sample_rate();
    let ratio = out_rate as f64 / handle.sample_rate as f64;
    let buffer = handle.buffer.clone();
    let start_proj = handle.position.load(std::sync::atomic::Ordering::Relaxed) as f64;
    let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(
        (start_proj * ratio) as usize,
    ));

    let stream = device
        .build_output_stream(
            config.config(),
            move |data: &mut [f32], _| {
                let buf = &buffer;
                let mut frame_counter = counter.load(std::sync::atomic::Ordering::Relaxed);
                for i in (0..data.len()).step_by(channels.max(1)) {
                    let proj_idx = (frame_counter as f64 / ratio) as usize;
                    let sample = if proj_idx < buf.len() { buf[proj_idx] } else { 0.0 };
                    for ch in 0..channels {
                        if i + ch < data.len() {
                            data[i + ch] = sample;
                        }
                    }
                    frame_counter += 1;
                }
                counter.store(frame_counter, std::sync::atomic::Ordering::Relaxed);
            },
            |err| eprintln!("cpal stream error: {err}"),
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}
