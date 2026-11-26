//! Persistent application settings (`config.toml`) and small filesystem helpers.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::timefmt::TimeFormat;

pub const CONFIG_FILE: &str = "config.toml";

// ---------------------------------------------------------------------------
// Small enums shared with the UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapTo {
    Off,
    Nearest,
    Prior,
}

impl SnapTo {
    pub const ALL: [SnapTo; 3] = [SnapTo::Off, SnapTo::Nearest, SnapTo::Prior];

    pub fn label(self) -> &'static str {
        match self {
            SnapTo::Off => "Off",
            SnapTo::Nearest => "Nearest",
            SnapTo::Prior => "Prior",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectionMode {
    StartEnd,
    StartLength,
    EndLength,
    CenterLength,
}

impl SelectionMode {
    pub const ALL: [SelectionMode; 4] = [
        SelectionMode::StartEnd,
        SelectionMode::StartLength,
        SelectionMode::EndLength,
        SelectionMode::CenterLength,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SelectionMode::StartEnd => "Start and End of Selection",
            SelectionMode::StartLength => "Start and Length of Selection",
            SelectionMode::EndLength => "End and Length of Selection",
            SelectionMode::CenterLength => "Center and Length of Selection",
        }
    }

    /// Labels of the two editable time boxes for this mode.
    pub fn field_labels(self) -> (&'static str, &'static str) {
        match self {
            SelectionMode::StartEnd => ("Start", "End"),
            SelectionMode::StartLength => ("Start", "Length"),
            SelectionMode::EndLength => ("End", "Length"),
            SelectionMode::CenterLength => ("Center", "Length"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FftWindow {
    Hanning,
    Hamming,
    Blackman,
    Rectangular,
}

impl FftWindow {
    pub const ALL: [FftWindow; 4] = [
        FftWindow::Hanning,
        FftWindow::Hamming,
        FftWindow::Blackman,
        FftWindow::Rectangular,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FftWindow::Hanning => "Hanning",
            FftWindow::Hamming => "Hamming",
            FftWindow::Blackman => "Blackman",
            FftWindow::Rectangular => "Rectangular",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FreqScale {
    Linear,
    Logarithmic,
    Mel,
}

impl FreqScale {
    pub const ALL: [FreqScale; 3] = [FreqScale::Linear, FreqScale::Logarithmic, FreqScale::Mel];

    pub fn label(self) -> &'static str {
        match self {
            FreqScale::Linear => "Linear",
            FreqScale::Logarithmic => "Logarithmic",
            FreqScale::Mel => "Mel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorScheme {
    ClassicAudacity,
    Grayscale,
    Thermal,
}

impl ColorScheme {
    pub const ALL: [ColorScheme; 3] = [
        ColorScheme::ClassicAudacity,
        ColorScheme::Grayscale,
        ColorScheme::Thermal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorScheme::ClassicAudacity => "Classic Audacity",
            ColorScheme::Grayscale => "Grayscale",
            ColorScheme::Thermal => "Thermal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FfmpegMode {
    System,
    Custom,
}

// ---------------------------------------------------------------------------
// Config sections
// ---------------------------------------------------------------------------

pub const FFT_SIZES: [usize; 7] = [256, 512, 1024, 2048, 4096, 8192, 16384];
pub const PROJECT_RATES: [u32; 4] = [44100, 48000, 88200, 96000];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpectrogramConfig {
    pub fft_size: usize,
    pub window: FftWindow,
    pub scale: FreqScale,
    pub gain_db: f32,
    pub range_db: f32,
    pub color_scheme: ColorScheme,
}

impl Default for SpectrogramConfig {
    fn default() -> Self {
        Self {
            fft_size: 2048,
            window: FftWindow::Hanning,
            scale: FreqScale::Logarithmic,
            gain_db: 0.0,
            range_db: 80.0,
            color_scheme: ColorScheme::ClassicAudacity,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FfmpegConfig {
    pub mode: FfmpegMode,
    pub custom_path: String,
    pub detected_version: String,
    pub detected_path: String,
}

impl Default for FfmpegConfig {
    fn default() -> Self {
        Self {
            mode: FfmpegMode::System,
            custom_path: String::new(),
            detected_version: String::new(),
            detected_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub cache_dir: String,
    pub clear_cache_on_exit: bool,
    pub project_rate: u32,
    pub snap_to: SnapTo,
    pub time_format: TimeFormat,
    pub selection_mode: SelectionMode,
    pub show_spectrogram: bool,
    pub spectrogram: SpectrogramConfig,
    pub ffmpeg: FfmpegConfig,
    pub shortcuts: BTreeMap<String, String>,
    pub window_size: [f32; 2],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cache_dir: default_cache_dir().to_string_lossy().to_string(),
            clear_cache_on_exit: false,
            project_rate: 48_000,
            snap_to: SnapTo::Off,
            time_format: TimeFormat::HmsMillis,
            selection_mode: SelectionMode::StartEnd,
            show_spectrogram: false,
            spectrogram: SpectrogramConfig::default(),
            ffmpeg: FfmpegConfig::default(),
            shortcuts: default_shortcuts(),
            window_size: [1220.0, 780.0],
        }
    }
}

impl Config {
    /// Writes `config.toml` next to the executable.
    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), e))?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&path, text).map_err(|e| format!("{}: {}", path.display(), e))
    }
}

/// Loads `config.toml`; any problem falls back to the defaults instead of aborting.
pub fn load() -> Config {
    match fs::read_to_string(config_path()) {
        Ok(text) => toml::from_str(&text).unwrap_or_default(),
        Err(_) => Config::default(),
    }
}

// ---------------------------------------------------------------------------
// Shortcuts
// ---------------------------------------------------------------------------

/// Stable action ids used both in the UI table and in `config.toml`.
pub const ACTIONS: &[(&str, &str)] = &[
    ("play_pause", "Play / Pause"),
    ("stop", "Stop"),
    ("split", "Split at Cursor"),
    ("cut", "Cut"),
    ("copy", "Copy"),
    ("paste", "Paste"),
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("zoom_in", "Zoom In"),
    ("zoom_out", "Zoom Out"),
    ("zoom_fit", "Zoom to Fit"),
    ("spectrogram", "Toggle Spectrogram"),
    ("preferences", "Preferences"),
];

pub fn default_shortcuts() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let entries = [
        ("play_pause", "Space"),
        ("stop", "S"),
        ("split", "Ctrl+I"),
        ("cut", "Ctrl+X"),
        ("copy", "Ctrl+C"),
        ("paste", "Ctrl+V"),
        ("undo", "Ctrl+Z"),
        ("redo", "Ctrl+Y"),
        ("zoom_in", "Ctrl+1"),
        ("zoom_out", "Ctrl+3"),
        ("zoom_fit", "Ctrl+F"),
        ("spectrogram", "Ctrl+Shift+S"),
        ("preferences", "Ctrl+P"),
    ];
    for (action, key) in entries {
        map.insert(action.to_string(), key.to_string());
    }
    map
}

// ---------------------------------------------------------------------------
// Paths and filesystem helpers
// ---------------------------------------------------------------------------

/// Directory that holds the executable (or the crate root during `cargo run`).
pub fn app_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    app_dir().join(CONFIG_FILE)
}

pub fn default_cache_dir() -> PathBuf {
    app_dir().join("cache")
}

/// Recursively sums the size of every regular file inside `path`.
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            total += dir_size(&entry.path());
        } else if meta.is_file() {
            total += meta.len();
        }
    }
    total
}

/// Removes every file and sub-directory inside `path` but keeps `path` itself.
pub fn clear_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    let entries = fs::read_dir(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let result = if p.is_dir() {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        };
        if let Err(e) = result {
            return Err(format!("{}: {}", p.display(), e));
        }
    }
    Ok(())
}

/// Human readable size, e.g. `1.42 GB`.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} bytes", bytes)
    }
}
