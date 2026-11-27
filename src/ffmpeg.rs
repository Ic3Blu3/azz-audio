//! FFmpeg discovery and the automatic updater used by
//! `Edit > Preferences > FFmpeg Library`.
//!
//! Stage 1 only detects the binary and can download/extract an official static
//! build into `<app_dir>/ffmpeg/`. Decoding and export are wired up in later
//! stages.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::config::{FfmpegConfig, FfmpegMode};

#[derive(Debug, Clone, Default)]
pub struct Detection {
    pub binary: String,
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum DownloadMsg {
    Progress { fraction: f32, message: String },
    Done { path: String, version: String },
    Failed(String),
}

pub fn resolve_binary(cfg: &FfmpegConfig) -> String {
    match cfg.mode {
        FfmpegMode::System => {
            // Prefer a bundled FFmpeg next to the executable, if present.
            let bundled = crate::config::app_dir().join("ffmpeg").join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
            if bundled.exists() {
                bundled.to_string_lossy().to_string()
            } else {
                "ffmpeg".to_string()
            }
        }
        FfmpegMode::Custom => {
            let custom = cfg.custom_path.trim();
            if custom.is_empty() {
                "ffmpeg".to_string()
            } else {
                let p = std::path::Path::new(custom);
                if p.is_relative() {
                    let joined = crate::config::app_dir().join(p);
                    if joined.exists() {
                        return joined.to_string_lossy().to_string();
                    }
                }
                custom.to_string()
            }
        }
    }
}

#[cfg(windows)]
pub fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_console(_cmd: &mut Command) {}

fn run_version(binary: &str) -> Result<String, String> {
    let mut cmd = Command::new(binary);
    cmd.arg("-version");
    hide_console(&mut cmd);
    match cmd.output() {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(stdout
                .lines()
                .next()
                .unwrap_or("FFmpeg (unknown version)")
                .trim()
                .to_string())
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let line = stderr
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("FFmpeg returned an error")
                .trim()
                .to_string();
            Err(line)
        }
        Err(err) => Err(format!("Could not run '{binary}': {err}")),
    }
}

pub fn version_of(binary: &str) -> Option<String> {
    run_version(binary).ok()
}

pub fn detect(cfg: &FfmpegConfig) -> Detection {
    let binary = resolve_binary(cfg);
    match run_version(&binary) {
        Ok(version) => Detection {
            binary,
            version: Some(version),
            error: None,
        },
        Err(error) => Detection {
            binary,
            version: None,
            error: Some(error),
        },
    }
}

// ---------------------------------------------------------------------------
// Updater
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
const DOWNLOAD_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
#[cfg(target_os = "linux")]
const DOWNLOAD_URL: &str =
    "https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz";
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const DOWNLOAD_URL: &str = "";

#[cfg(target_os = "windows")]
const ARCHIVE_NAME: &str = "ffmpeg-release-essentials.zip";
#[cfg(target_os = "linux")]
const ARCHIVE_NAME: &str = "ffmpeg-release-amd64-static.tar.xz";
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const ARCHIVE_NAME: &str = "ffmpeg-archive";

fn exe_name() -> &'static str {
    if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// Starts the download/extract job in a background thread.
pub fn start_update(app_dir: PathBuf) -> Receiver<DownloadMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if let Err(err) = run_update(&app_dir, &tx) {
            let _ = tx.send(DownloadMsg::Failed(err));
        }
    });
    rx
}

fn run_update(app_dir: &Path, tx: &Sender<DownloadMsg>) -> Result<(), String> {
    if DOWNLOAD_URL.is_empty() {
        return Err("Automatic FFmpeg updates are only implemented for Windows and Linux.".to_string());
    }

    let work_dir = app_dir.join("ffmpeg_update");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).map_err(|e| format!("{}: {e}", work_dir.display()))?;

    let archive = work_dir.join(ARCHIVE_NAME);
    let _ = tx.send(DownloadMsg::Progress {
        fraction: 0.0,
        message: "Connecting to the FFmpeg mirror...".to_string(),
    });
    download(DOWNLOAD_URL, &archive, tx)?;

    let _ = tx.send(DownloadMsg::Progress {
        fraction: 0.85,
        message: "Extracting the archive...".to_string(),
    });
    let extract_dir = work_dir.join("extracted");
    fs::create_dir_all(&extract_dir).map_err(|e| format!("{}: {e}", extract_dir.display()))?;
    extract(&archive, &extract_dir)?;

    let found = find_file(&extract_dir, exe_name())
        .ok_or_else(|| "The downloaded archive does not contain an FFmpeg binary.".to_string())?;

    let target_dir = app_dir.join("ffmpeg");
    fs::create_dir_all(&target_dir).map_err(|e| format!("{}: {e}", target_dir.display()))?;
    let target = target_dir.join(exe_name());
    fs::copy(&found, &target)
        .map_err(|e| format!("Could not copy FFmpeg to {}: {e}", target.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
    }

    let version = version_of(&target.to_string_lossy())
        .unwrap_or_else(|| "FFmpeg (downloaded)".to_string());

    let _ = fs::remove_dir_all(&work_dir);
    let _ = tx.send(DownloadMsg::Done {
        path: target.to_string_lossy().to_string(),
        version,
    });
    Ok(())
}

fn download(url: &str, destination: &Path, tx: &Sender<DownloadMsg>) -> Result<(), String> {
    let response = ureq::get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let total: Option<u64> = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok());
    let mut reader = response.into_reader();
    let mut file = fs::File::create(destination)
        .map_err(|e| format!("{}: {e}", destination.display()))?;

    let mut buffer = vec![0u8; 128 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_percent: u64 = u64::MAX;

    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("Download interrupted: {e}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("{}: {e}", destination.display()))?;
        downloaded += read as u64;

        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = downloaded.saturating_mul(100) / total;
            if percent != last_percent {
                last_percent = percent;
                let _ = tx.send(DownloadMsg::Progress {
                    fraction: (downloaded as f32 / total as f32).clamp(0.0, 0.85),
                    message: format!(
                        "Downloading FFmpeg... {} / {}",
                        mb(downloaded),
                        mb(total)
                    ),
                });
            }
        }
    }

    file.flush().map_err(|e| e.to_string())?;
    if downloaded == 0 {
        return Err("The server returned an empty file.".to_string());
    }
    Ok(())
}

fn extract(archive: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let file = fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Invalid ZIP: {e}"))?;
        zip.extract(destination)
            .map_err(|e| format!("Could not extract the ZIP: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        let mut cmd = Command::new("tar");
        cmd.arg("-xJf")
            .arg(archive)
            .arg("-C")
            .arg(destination);
        let output = cmd
            .output()
            .map_err(|e| format!("Could not run tar: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "tar failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (archive, destination);
        Err("Extraction is not implemented on this platform.".to_string())
    }
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else {
            let file_name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
            if file_name == name.to_ascii_lowercase() {
                return Some(path);
            }
        }
    }
    None
}
