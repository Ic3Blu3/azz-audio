//! Timeline: time ruler, track lanes, waveform rendering from the peak cache,
//! selection and playhead. Stage 2 adds real waveform rendering from imported
//! audio; editing operations arrive in Stage 3.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use bytemuck;
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use crate::config::{Config, SnapTo};
use crate::project::{Project, Source};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    None,
    Selection,
    Playhead,
}

#[derive(Debug, Clone)]
pub struct TimelineState {
    pub samples_per_pixel: f64,
    pub scroll_samples: f64,
    pub playhead: i64,
    pub selection_start: i64,
    pub selection_end: i64,
    pub has_selection: bool,
    pub project_len: i64,
    pub dragging: DragMode,
    pub last_view_width: f32,
}

impl TimelineState {
    pub fn new(rate: u32) -> Self {
        Self {
            samples_per_pixel: 0.0,
            scroll_samples: 0.0,
            playhead: 0,
            selection_start: 0,
            selection_end: 0,
            has_selection: false,
            project_len: rate as i64 * 30,
            dragging: DragMode::None,
            last_view_width: 800.0,
        }
    }

    pub fn selection(&self) -> (i64, i64) {
        (
            self.selection_start.min(self.selection_end),
            self.selection_start.max(self.selection_end),
        )
    }

    pub fn set_selection(&mut self, a: i64, b: i64) {
        self.selection_start = a.max(0);
        self.selection_end = b.max(0);
        self.has_selection = self.selection_start != self.selection_end;
    }

    pub fn zoom_by(&mut self, factor: f64, anchor_sample: f64, anchor_x: f32, area_left: f32) {
        let new_spp = (self.samples_per_pixel * factor).clamp(1.0 / 64.0, 1_000_000.0);
        if (new_spp - self.samples_per_pixel).abs() < f64::EPSILON {
            return;
        }
        let offset_px = (anchor_x - area_left) as f64;
        self.samples_per_pixel = new_spp;
        self.scroll_samples = (anchor_sample - offset_px * new_spp).max(0.0);
    }

    pub fn zoom_fit(&mut self, area_width: f32) {
        let width = area_width.max(50.0) as f64;
        self.samples_per_pixel = (self.project_len as f64 / width).max(1.0 / 64.0);
        self.scroll_samples = 0.0;
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.project_len = rate as i64 * 30;
        self.playhead = self.playhead.clamp(0, self.project_len);
        self.selection_start = self.selection_start.min(self.project_len);
        self.selection_end = self.selection_end.min(self.project_len);
    }
}

fn snap_sample(config: &Config, sample: i64, rate: u32) -> i64 {
    let sample = sample.max(0);
    let grid = (rate as i64 / 100).max(1); // 10 ms grid
    match config.snap_to {
        SnapTo::Off => sample,
        SnapTo::Nearest => ((sample + grid / 2) / grid) * grid,
        SnapTo::Prior => (sample / grid) * grid,
    }
}

fn ruler_label(seconds: f64, step: f64) -> String {
    if step >= 1.0 {
        let total = seconds.round() as i64;
        let h = total / 3600;
        let m = (total / 60) % 60;
        let s = total % 60;
        if h > 0 {
            format!("{}:{:02}:{:02}", h, m, s)
        } else {
            format!("{}:{:02}", m, s)
        }
    } else if step >= 0.1 {
        format!("{:.1} s", seconds)
    } else {
        format!("{:.3} s", seconds)
    }
}

fn pcm_samples(src: &Source) -> &[f32] {
    match &src.pcm {
        Some(mmap) => bytemuck::cast_slice(mmap.as_ref()),
        None => &[],
    }
}

fn classic_lut(norm: f32, scheme: crate::config::ColorScheme) -> Color32 {
    use crate::config::ColorScheme;
    match scheme {
        ColorScheme::Grayscale => {
            let v = (norm * 255.0) as u8;
            Color32::from_rgb(v, v, v)
        }
        ColorScheme::Thermal => {
            // blue -> red
            let r = (norm * 255.0) as u8;
            let b = ((1.0 - norm) * 255.0) as u8;
            Color32::from_rgb(r, 0, b)
        }
        ColorScheme::ClassicAudacity => {
            // stops: gray #D2D2D2 (0), blue #5078DC (0.25), purple #B43296 (0.5), red #E63232 (0.75), orange #F0B41E (0.9), white (1.0)
            let stops: [(f32, (u8, u8, u8)); 6] = [
                (0.0, (0xD2, 0xD2, 0xD2)),
                (0.2, (0x50, 0x78, 0xDC)),
                (0.4, (0xB4, 0x32, 0x96)),
                (0.6, (0xE6, 0x32, 0x32)),
                (0.8, (0xF0, 0xB4, 0x1E)),
                (1.0, (0xFF, 0xFF, 0xFF)),
            ];
            // find segment
            let mut i = 0;
            while i + 1 < stops.len() && norm > stops[i + 1].0 {
                i += 1;
            }
            let (t0, c0) = stops[i];
            let (t1, c1) = stops[(i + 1).min(stops.len() - 1)];
            let denom = (t1 - t0).max(1e-6);
            let f = ((norm - t0) / denom).clamp(0.0, 1.0);
            let r = (c0.0 as f32 + (c1.0 as f32 - c0.0 as f32) * f) as u8;
            let g = (c0.1 as f32 + (c1.1 as f32 - c0.1 as f32) * f) as u8;
            let b = (c0.2 as f32 + (c1.2 as f32 - c0.2 as f32) * f) as u8;
            Color32::from_rgb(r, g, b)
        }
    }
}

fn compute_spectrogram_image(pcm: &[f32], config: &Config) -> Option<egui::ColorImage> {
    let n_fft = config.spectrogram.fft_size.max(256);
    if pcm.len() < n_fft {
        return None;
    }
    let hop = (n_fft / 2).max(1);
    // window
    let window: Vec<f32> = (0..n_fft)
        .map(|k| {
            let x = k as f32 / (n_fft as f32 - 1.0);
            match config.spectrogram.window {
                crate::config::FftWindow::Hanning => 0.5 - 0.5 * (2.0 * std::f32::consts::PI * x).cos(),
                crate::config::FftWindow::Hamming => 0.54 - 0.46 * (2.0 * std::f32::consts::PI * x).cos(),
                crate::config::FftWindow::Blackman => {
                    0.42 - 0.5 * (2.0 * std::f32::consts::PI * x).cos()
                        + 0.08 * (4.0 * std::f32::consts::PI * x).cos()
                }
                crate::config::FftWindow::Rectangular => 1.0,
            }
        })
        .collect();
    let n_frames = (pcm.len().saturating_sub(n_fft)) / hop + 1;
    let n_bins = n_fft / 2 + 1;
    if n_frames == 0 {
        return None;
    }
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(n_fft);

    let gain = config.spectrogram.gain_db;
    let range = config.spectrogram.range_db.max(1.0);

    let mut image = egui::ColorImage::filled([n_frames, n_bins], Color32::BLACK);
    let mut buf = vec![Complex::new(0.0f32, 0.0f32); n_fft];
    for fi in 0..n_frames {
        let start = fi * hop;
        for k in 0..n_fft {
            let s = pcm.get(start + k).copied().unwrap_or(0.0);
            buf[k] = Complex::new(s * window[k], 0.0);
        }
        fft.process(&mut buf);
        for b in 0..n_bins {
            let mag = buf[b].norm().max(1e-12);
            let db = 20.0 * mag.log10();
            let norm = ((db - (gain - range)) / range).clamp(0.0, 1.0);
            let color = classic_lut(norm, config.spectrogram.color_scheme);
            image.pixels[fi * n_bins + (n_bins - 1 - b)] = color;
        }
    }
    Some(image)
}

fn ensure_spectrogram_texture(src: &mut Source, config: &Config, ctx: &egui::Context) {
    if src.spectrogram_texture.is_some() {
        return;
    }
    src.load_media();
    let pcm = src.pcm_samples();
    if pcm.is_empty() {
        return;
    }
    if let Some(img) = compute_spectrogram_image(pcm, config) {
        let tex = ctx.load_texture(
            format!("spec_{}", src.id),
            img,
            egui::TextureOptions::LINEAR,
        );
        src.spectrogram_texture = Some(tex);
    }
}

fn choose_peak_level<'a>(
    levels: &'a [crate::cache::PeakLevel],
    spp: f64,
) -> Option<&'a crate::cache::PeakLevel> {
    // Prefer the finest level whose bucket size >= samples per pixel.
    let mut best: Option<&crate::cache::PeakLevel> = None;
    for l in levels {
        if l.bucket_size as f64 >= spp {
            match best {
                None => best = Some(l),
                Some(b) if l.bucket_size < b.bucket_size => best = Some(l),
                _ => {}
            }
        }
    }
    best.or_else(|| levels.last())
}

fn draw_clip_waveform(
    painter_ref: &egui::Painter,
    wave_rect: Rect,
    clip: &crate::project::Clip,
    src: &Source,
    view_start: f64,
    spp: f64,
    area_left: f32,
) {
    let center_y = wave_rect.center().y;
    let amp_scale = wave_rect.height() * 0.42;
    let clip_start = clip.timeline_start as f64;
    let clip_end = clip_start + clip.length as f64;

    let p = painter_ref.with_clip_rect(wave_rect);

    if spp < 1.0 {
        // Zoomed in beyond 1 sample/pixel: draw connecting lines + dots.
        let samples = pcm_samples(src);
        if samples.is_empty() {
            return;
        }
        let first_src = (clip.source_offset as f64).max(0.0) as usize;
        let last_src = ((clip.source_offset as f64 + clip.length as f64) as usize)
            .min(samples.len());
        if last_src <= first_src {
            return;
        }
        let mut prev: Option<egui::Pos2> = None;
        for i in first_src..last_src {
            if i >= samples.len() {
                break;
            }
            let amp = samples[i];
            let timeline_sample = clip.timeline_start as f64 + (i as f64 - clip.source_offset as f64);
            if timeline_sample < view_start
                || timeline_sample > view_start + wave_rect.width() as f64 * spp
            {
                prev = None;
                continue;
            }
            let x = area_left + ((timeline_sample - view_start) / spp) as f32;
            let y = center_y - amp * amp_scale;
            let pt = pos2(x, y);
            if let Some(pp) = prev {
                p.line_segment([pp, pt], Stroke::new(1.0, theme::WAVE_OUTER));
            }
            p.circle_filled(pt, 2.0, theme::WAVE_OUTER);
            prev = Some(pt);
        }
        return;
    }

    let Some(peaks) = &src.peaks else {
        return;
    };
    let Some(level) = choose_peak_level(&peaks.levels, spp) else {
        return;
    };
    let bs = level.bucket_size;

    let view_end = view_start + wave_rect.width() as f64 * spp;

    for px in 0..(wave_rect.width() as usize) {
        let x = wave_rect.left() + px as f32;
        let col_start = view_start + px as f64 * spp;
        let col_end = col_start + spp;

        let seg_start = col_start.max(clip_start);
        let seg_end = col_end.min(clip_end);
        if seg_end <= seg_start {
            continue;
        }

        let src_start = (clip.source_offset as f64 + (seg_start - clip_start)) as usize;
        let src_end = (clip.source_offset as f64 + (seg_end - clip_start)) as usize;
        let src_start = src_start.min(src.num_samples);
        let src_end = src_end.min(src.num_samples);
        if src_end <= src_start {
            continue;
        }

        let b0 = src_start / bs;
        let b1 = (src_end.saturating_sub(1)) / bs;
        let last_bucket = level.buckets.len().saturating_sub(1);
        let b1 = b1.min(last_bucket);
        if b0 > b1 || b0 >= level.buckets.len() {
            continue;
        }

        let mut min = level.buckets[b0][0];
        let mut max = level.buckets[b0][1];
        let mut rms = level.buckets[b0][2].abs();
        for b in (b0 + 1)..=b1 {
            let bucket = level.buckets[b];
            if bucket[0] < min {
                min = bucket[0];
            }
            if bucket[1] > max {
                max = bucket[1];
            }
            if bucket[2].abs() > rms {
                rms = bucket[2].abs();
            }
        }

        let y_max = center_y - max * amp_scale;
        let y_min = center_y - min * amp_scale;
        p.line_segment([pos2(x, y_max), pos2(x, y_min)], Stroke::new(1.0, theme::WAVE_OUTER));
        let y_rms_top = center_y - rms * amp_scale;
        let y_rms_bot = center_y + rms * amp_scale;
        p.line_segment([pos2(x, y_rms_top), pos2(x, y_rms_bot)], Stroke::new(1.0, theme::WAVE_RMS));
        let _ = view_end;
    }
}

/// Draws the timeline and handles mouse interaction.
pub fn show(ui: &mut Ui, state: &mut TimelineState, config: &Config, rate: u32, project: &mut Project) -> bool {
    let full = ui.available_rect_before_wrap();
    if full.width() < 120.0 || full.height() < 80.0 {
        return false;
    }

    let panel_w = 170.0_f32;
    let area_left = full.left() + panel_w;
    let area_width = (full.right() - area_left).max(1.0);

    if state.samples_per_pixel <= 0.0 {
        state.zoom_fit(area_width);
    }
    state.last_view_width = area_width;

    let spp = state.samples_per_pixel;
    let rate_f = rate.max(1) as f64;
    let view_start = state.scroll_samples;
    let sample_of = |x: f32| view_start + (x - area_left) as f64 * spp;
    let x_of = |sample: f64| area_left + ((sample - view_start) / spp) as f32;

    let mut changed = false;

    let ruler_h = 24.0;
    let track_h = 108.0_f32;

    // ---- Ruler row ---------------------------------------------------------
    let (ruler_rect, ruler_resp) = ui.allocate_exact_size(vec2(full.width(), ruler_h), Sense::click_and_drag());
    let ruler_wave_rect = Rect::from_min_max(pos2(area_left, ruler_rect.top()), pos2(full.right(), ruler_rect.bottom()));
    let corner_rect = Rect::from_min_max(full.min, pos2(area_left, ruler_rect.bottom()));

    if let Some(pos) = ruler_resp.interact_pointer_pos() {
        if ruler_resp.clicked() || ruler_resp.dragged() {
            let sample = snap_sample(config, sample_of(pos.x) as i64, rate).clamp(0, state.project_len);
            if sample != state.playhead {
                state.playhead = sample;
                changed = true;
            }
            state.dragging = DragMode::Playhead;
        }
    }

    ui.painter().rect_filled(corner_rect, 0.0, theme::RULER_BG);
    ui.painter().rect_filled(ruler_wave_rect, 0.0, theme::RULER_BG);
    ui.painter().line_segment(
        [ruler_wave_rect.left_bottom(), ruler_wave_rect.right_bottom()],
        Stroke::new(1.0, theme::BORDER_DARK),
    );

    // Ruler ticks.
    let px_per_second = rate_f / spp;
    let candidates = [
        0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0,
        60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
    ];
    let step = candidates
        .iter()
        .copied()
        .find(|s| s * px_per_second >= 78.0)
        .unwrap_or(3600.0);
    let view_start_sec = view_start / rate_f;
    let view_end_sec = view_start_sec + area_width as f64 * spp / rate_f;
    let first_tick = (view_start_sec / step).floor() * step;
    let label_font = FontId::proportional(10.0);
    let tick_color = Color32::from_rgb(0x5A, 0x5A, 0x5A);

    let mut t = first_tick;
    while t <= view_end_sec + step {
        let x = x_of(t * rate_f);
        if x >= ruler_rect.left() - 1.0 && x <= ruler_rect.right() + 1.0 {
            ui.painter().line_segment(
                [pos2(x, ruler_rect.top() + 6.0), pos2(x, ruler_rect.bottom())],
                Stroke::new(1.0, tick_color),
            );
            ui.painter().text(
                pos2(x + 3.0, ruler_rect.top() + 4.0),
                Align2::LEFT_TOP,
                ruler_label(t, step),
                label_font.clone(),
                theme::TEXT_WEAK,
            );
            let minor = step / 5.0;
            for k in 1..5 {
                let tm = t + minor * k as f64;
                let xm = x_of(tm * rate_f);
                if xm > ruler_rect.left() && xm < ruler_rect.right() {
                    ui.painter().line_segment(
                        [pos2(xm, ruler_rect.bottom() - 5.0), pos2(xm, ruler_rect.bottom())],
                        Stroke::new(1.0, Color32::from_rgb(0x8A, 0x8A, 0x8A)),
                    );
                }
            }
            ui.painter().line_segment(
                [pos2(x, ruler_rect.bottom()), pos2(x, full.bottom())],
                Stroke::new(1.0, Color32::from_rgb(0xCE, 0xCE, 0xCE)),
            );
        }
        t += step;
    }

    // ---- Tracks ------------------------------------------------------------
    let tracks_top;
    let mut tracks_bottom = ruler_rect.bottom();

    if config.show_spectrogram {
        let ctx = ui.ctx().clone();
        for src in project.sources.iter_mut() {
            ensure_spectrogram_texture(src, config, &ctx);
        }
    }

    if project.tracks.is_empty() {
        let (lane_rect, _lane_resp) =
            ui.allocate_exact_size(vec2(full.width(), track_h + 16.0), Sense::hover());
        tracks_top = lane_rect.top();
        tracks_bottom = lane_rect.bottom();
        let panel_rect = Rect::from_min_max(lane_rect.left_top(), pos2(area_left, lane_rect.bottom()));
        let wave_rect = Rect::from_min_max(pos2(area_left, lane_rect.top()), lane_rect.right_bottom());

        ui.painter().rect_filled(panel_rect, 0.0, theme::PANEL_BG);
        ui.painter().line_segment(
            [panel_rect.right_top(), panel_rect.right_bottom()],
            Stroke::new(1.0, theme::BORDER_DARK),
        );
        ui.painter().rect_filled(wave_rect, 0.0, theme::TRACK_BG);
        ui.painter().rect_stroke(wave_rect, 0.0, Stroke::new(1.0, theme::BORDER_DARK), StrokeKind::Inside);

        let center_y = wave_rect.center().y;
        ui.painter().line_segment(
            [pos2(wave_rect.left(), center_y), pos2(wave_rect.right(), center_y)],
            Stroke::new(1.0, theme::ZERO_LINE),
        );

        ui.painter().text(
            wave_rect.center() - vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            "Nenhum áudio carregado",
            FontId::proportional(13.0),
            Color32::from_rgb(0x6E, 0x6E, 0x6E),
        );
        ui.painter().text(
            wave_rect.center() + vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            "Arquivo > Importar Áudio",
            FontId::proportional(10.5),
            Color32::from_rgb(0x86, 0x86, 0x86),
        );
    } else {
        tracks_top = ruler_rect.bottom();
        for track in &project.tracks {
            let (lane_rect, _lane_resp) = ui.allocate_exact_size(vec2(full.width(), track_h), Sense::click_and_drag());
            tracks_bottom = lane_rect.bottom();

            let panel_rect = Rect::from_min_max(lane_rect.left_top(), pos2(area_left, lane_rect.bottom()));
            let wave_rect = Rect::from_min_max(pos2(area_left, lane_rect.top()), lane_rect.right_bottom());

            let wave_id = ui.scope_id().with(("wave", track.id));
            let wave_resp = ui.interact(wave_rect, wave_id, Sense::click_and_drag());

            if wave_resp.drag_started() {
                if let Some(pos) = wave_resp.interact_pointer_pos() {
                    let sample = snap_sample(config, sample_of(pos.x) as i64, rate).clamp(0, state.project_len);
                    state.selection_start = sample;
                    state.selection_end = sample;
                    state.has_selection = false;
                    state.dragging = DragMode::Selection;
                }
            }
            if wave_resp.dragged() && state.dragging == DragMode::Selection {
                if let Some(pos) = wave_resp.interact_pointer_pos() {
                    let sample = snap_sample(config, sample_of(pos.x) as i64, rate).clamp(0, state.project_len);
                    if sample != state.selection_end {
                        state.selection_end = sample;
                        state.has_selection = state.selection_start != state.selection_end;
                        changed = true;
                    }
                }
            }
            if wave_resp.clicked() {
                if let Some(pos) = wave_resp.interact_pointer_pos() {
                    let sample = snap_sample(config, sample_of(pos.x) as i64, rate).clamp(0, state.project_len);
                    state.playhead = sample;
                    state.has_selection = false;
                    state.selection_start = sample;
                    state.selection_end = sample;
                    changed = true;
                }
            }

            // Panel.
            ui.painter().rect_filled(panel_rect, 0.0, theme::PANEL_BG);
            ui.painter().line_segment(
                [panel_rect.right_top(), panel_rect.right_bottom()],
                Stroke::new(1.0, theme::BORDER_DARK),
            );
            ui.painter().line_segment(
                [panel_rect.left_bottom(), panel_rect.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            let header = Rect::from_min_size(panel_rect.min, vec2(panel_rect.width(), 22.0));
            ui.painter().rect_filled(header, 0.0, Color32::from_rgb(0xD0, 0xD0, 0xD0));
            ui.painter().line_segment(
                [header.left_bottom(), header.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            ui.painter().text(
                pos2(header.left() + 6.0, header.center().y),
                Align2::LEFT_CENTER,
                &track.name,
                FontId::proportional(12.0),
                theme::TEXT,
            );

            // Mute / Solo.
            let mute_rect = Rect::from_min_size(pos2(panel_rect.left() + 6.0, header.bottom() + 6.0), vec2(30.0, 18.0));
            let solo_rect = Rect::from_min_size(pos2(mute_rect.right() + 4.0, header.bottom() + 6.0), vec2(30.0, 18.0));
            for (r, label) in [(mute_rect, "Mute"), (solo_rect, "Solo")] {
                ui.painter().rect_filled(r, 2.0, Color32::from_rgb(0xE8, 0xE8, 0xE8));
                ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(9.5),
                    theme::TEXT_WEAK,
                );
            }

            // Amplitude ruler on the right edge of the panel.
            let amp_left = panel_rect.right() - 40.0;
            ui.painter().line_segment(
                [pos2(amp_left, header.bottom()), pos2(amp_left, panel_rect.bottom())],
                Stroke::new(1.0, theme::BORDER),
            );
            let amp_font = FontId::proportional(9.5);
            for amp in [1.0_f32, 0.5, 0.0, -0.5, -1.0] {
                let y = wave_rect.center().y - amp * wave_rect.height() * 0.42;
                ui.painter().text(
                    pos2(amp_left + 4.0, y),
                    Align2::LEFT_CENTER,
                    format!("{:.1}", amp),
                    amp_font.clone(),
                    theme::TEXT_WEAK,
                );
                ui.painter().line_segment(
                    [pos2(amp_left, y), pos2(amp_left + 3.0, y)],
                    Stroke::new(1.0, theme::BORDER_DARK),
                );
            }

            // Wave area.
            ui.painter().rect_filled(wave_rect, 0.0, theme::TRACK_BG);

            // Clips.
            for clip in &track.clips {
                let clip_left = x_of(clip.timeline_start as f64).max(wave_rect.left());
                let clip_right = x_of((clip.timeline_start + clip.length) as f64).min(wave_rect.right());
                if clip_right <= clip_left {
                    continue;
                }
                let clip_rect = Rect::from_min_max(
                    pos2(clip_left, wave_rect.top() + 2.0),
                    pos2(clip_right, wave_rect.bottom() - 2.0),
                );
                ui.painter().rect_filled(clip_rect, 0.0, theme::CLIP_BG);
                ui.painter().rect_stroke(
                    clip_rect,
                    0.0,
                    Stroke::new(1.0, Color32::from_rgb(0x8C, 0x8C, 0x8C)),
                    StrokeKind::Inside,
                );

                if config.show_spectrogram {
                    if let Some(src) = project.source(clip.source_id) {
                        if let Some(tex) = &src.spectrogram_texture {
                            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                            ui.painter().image(tex.id(), clip_rect, uv, Color32::WHITE);
                        }
                    }
                } else if let Some(src) = project.source(clip.source_id) {
                    draw_clip_waveform(&ui.painter(), wave_rect, clip, src, view_start, spp, area_left);
                }
            }

            // Zero line.
            ui.painter().line_segment(
                [
                    pos2(wave_rect.left(), wave_rect.center().y),
                    pos2(wave_rect.right(), wave_rect.center().y),
                ],
                Stroke::new(1.0, theme::ZERO_LINE),
            );

            // Selection.
            if state.has_selection {
                let (sel_a, sel_b) = state.selection();
                let x1 = x_of(sel_a as f64).max(wave_rect.left());
                let x2 = x_of(sel_b as f64).min(wave_rect.right());
                if x2 > x1 {
                    let sel_rect = Rect::from_min_max(pos2(x1, wave_rect.top()), pos2(x2, wave_rect.bottom()));
                    ui.painter().rect_filled(sel_rect, 0.0, theme::SELECTION_FILL);
                    ui.painter().line_segment(
                        [pos2(x1, sel_rect.top()), pos2(x1, sel_rect.bottom())],
                        Stroke::new(1.0, theme::SELECTION),
                    );
                    ui.painter().line_segment(
                        [pos2(x2, sel_rect.top()), pos2(x2, sel_rect.bottom())],
                        Stroke::new(1.0, theme::SELECTION),
                    );
                }
            }

            // Playhead.
            let ph_x = x_of(state.playhead as f64);
            if ph_x >= wave_rect.left() - 1.0 && ph_x <= wave_rect.right() + 1.0 {
                ui.painter().line_segment(
                    [pos2(ph_x, ruler_rect.top()), pos2(ph_x, wave_rect.bottom())],
                    Stroke::new(1.5, theme::PLAYHEAD),
                );
            }

            ui.painter().rect_stroke(wave_rect, 0.0, Stroke::new(1.0, theme::BORDER_DARK), StrokeKind::Inside);
        }
    }

    // Hover zoom / scroll (combined over the track stack).
    let tracks_rect = Rect::from_min_max(pos2(full.left(), tracks_top), pos2(full.right(), tracks_bottom));
    let tracks_hover = ui.interact(tracks_rect, ui.scope_id().with("tracks_hover"), Sense::hover());
    if tracks_hover.hovered() {
        let (scroll, modifiers, pointer) = ui.input(|i| {
            (
                i.smooth_scroll_delta,
                i.modifiers,
                i.pointer.hover_pos(),
            )
        });
        if (modifiers.command || modifiers.ctrl) && scroll.y != 0.0 {
            if let Some(p) = pointer {
                let anchor = sample_of(p.x);
                let factor = if scroll.y > 0.0 { 1.0 / 1.25 } else { 1.25 };
                state.zoom_by(factor, anchor, p.x, area_left);
                changed = true;
            }
        } else if modifiers.shift && scroll.y != 0.0 {
            state.scroll_samples = (state.scroll_samples - scroll.y as f64 * spp * 0.6).max(0.0);
            changed = true;
        }
    }

    // Keep the view inside the project.
    let max_scroll = (state.project_len as f64 - area_width as f64 * state.samples_per_pixel).max(0.0);
    state.scroll_samples = state.scroll_samples.clamp(0.0, max_scroll);

    changed
}
