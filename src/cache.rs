//! FFmpeg decoding into a raw `f32le` cache file and the hierarchical
//! (pyramidal) peak cache used for O(1) waveform rendering.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};

use bytemuck;
use rayon::prelude::*;

use crate::ffmpeg;
use crate::project::Source;

/// Peak resolution levels (samples per bucket), coarsest last.
pub const PEAK_LEVELS: [usize; 5] = [64, 256, 1024, 4096, 16384];

#[derive(Debug, Clone)]
pub struct PeakLevel {
    pub bucket_size: usize,
    pub buckets: Vec<[f32; 3]>, // (min, max, rms)
}

#[derive(Debug, Clone)]
pub struct PeakData {
    pub num_samples: usize,
    pub sample_rate: u32,
    pub levels: Vec<PeakLevel>,
}

pub enum ImportMsg {
    Progress {
        file: String,
        fraction: f32,
        message: String,
    },
    FileDone {
        source: Source,
    },
    Failed {
        file: String,
        error: String,
    },
    AllDone,
}

pub fn load_peaks(path: &Path) -> Option<PeakData> {
    let data = fs::read(path).ok()?;
    if data.len() < 8 + 4 + 4 + 8 + 4 {
        return None;
    }
    let mut cur = 0usize;
    if &data[cur..cur + 8] != b"AZZPEAK\0" {
        return None;
    }
    cur += 8;
    let _version = u32::from_le_bytes(data[cur..cur + 4].try_into().ok()?);
    cur += 4;
    let sample_rate = u32::from_le_bytes(data[cur..cur + 4].try_into().ok()?);
    cur += 4;
    let num_samples = u64::from_le_bytes(data[cur..cur + 8].try_into().ok()?) as usize;
    cur += 8;
    let num_levels = u32::from_le_bytes(data[cur..cur + 4].try_into().ok()?) as usize;
    cur += 4;
    let mut levels = Vec::with_capacity(num_levels);
    for _ in 0..num_levels {
        if cur + 4 + 8 > data.len() {
            return None;
        }
        let bs = u32::from_le_bytes(data[cur..cur + 4].try_into().ok()?) as usize;
        cur += 4;
        let n = u64::from_le_bytes(data[cur..cur + 8].try_into().ok()?) as usize;
        cur += 8;
        if cur + n * 3 * 4 > data.len() {
            return None;
        }
        let mut buckets = Vec::with_capacity(n);
        for _ in 0..n {
            let min = f32::from_le_bytes(data[cur..cur + 4].try_into().ok()?);
            cur += 4;
            let max = f32::from_le_bytes(data[cur..cur + 4].try_into().ok()?);
            cur += 4;
            let rms = f32::from_le_bytes(data[cur..cur + 4].try_into().ok()?);
            cur += 4;
            buckets.push([min, max, rms]);
        }
        levels.push(PeakLevel {
            bucket_size: bs,
            buckets,
        });
    }
    Some(PeakData {
        num_samples,
        sample_rate,
        levels,
    })
}

fn write_peaks(pcm: &[f32], peak_path: &Path, sample_rate: u32) -> Result<(), String> {
    let mut file = File::create(peak_path).map_err(|e| format!("{}: {e}", peak_path.display()))?;
    file.write_all(b"AZZPEAK\0")
        .map_err(|e| e.to_string())?;
    file.write_all(&1u32.to_le_bytes()).map_err(|e| e.to_string())?; // version
    file.write_all(&sample_rate.to_le_bytes())
        .map_err(|e| e.to_string())?;
    file.write_all(&(pcm.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    file.write_all(&(PEAK_LEVELS.len() as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;

    for &bs in PEAK_LEVELS.iter() {
        let n = (pcm.len() + bs - 1) / bs;
        let buckets: Vec<[f32; 3]> = (0..n)
            .into_par_iter()
            .map(|b| {
                let start = b * bs;
                let end = (start + bs).min(pcm.len());
                let slice = &pcm[start..end];
                if slice.is_empty() {
                    return [0.0f32, 0.0f32, 0.0f32];
                }
                let mut min = slice[0];
                let mut max = slice[0];
                let mut sumsq = 0.0f64;
                for &s in slice {
                    if s < min {
                        min = s;
                    }
                    if s > max {
                        max = s;
                    }
                    sumsq += (s as f64) * (s as f64);
                }
                let rms = (sumsq / slice.len() as f64).sqrt() as f32;
                [min, max, rms]
            })
            .collect();

        file.write_all(&(bs as u32).to_le_bytes())
            .map_err(|e| e.to_string())?;
        file.write_all(&(n as u64).to_le_bytes())
            .map_err(|e| e.to_string())?;
        for bucket in &buckets {
            for v in bucket {
                file.write_all(&v.to_le_bytes()).map_err(|e| e.to_string())?;
            }
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn import_file(
    ffmpeg_bin: &str,
    cache_dir: &Path,
    rate: u32,
    input: &Path,
    tx: &Sender<ImportMsg>,
) -> Result<Source, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);

    let src_dir = cache_dir.join("sources");
    fs::create_dir_all(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?;

    let pcm_path = src_dir.join(format!("{id}.pcm"));
    let peak_path = src_dir.join(format!("{id}.peak"));
    let name = input
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "audio".to_string());

    let _ = tx.send(ImportMsg::Progress {
        file: name.clone(),
        fraction: 0.05,
        message: "Decoding with FFmpeg...".to_string(),
    });

    // Decode to raw f32le mono at project rate.
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.arg("-y")
        .arg("-i")
        .arg(input)
        .arg("-vn")
        .arg("-ac")
        .arg("1")
        .arg("-ar")
        .arg(rate.to_string())
        .arg("-f")
        .arg("f32le")
        .arg(&pcm_path);
    ffmpeg::hide_console(&mut cmd);
    let output = cmd.output().map_err(|e| format!("Could not run FFmpeg: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("FFmpeg failed")
            .trim()
            .to_string();
        let _ = fs::remove_file(&pcm_path);
        return Err(line);
    }

    let meta = fs::metadata(&pcm_path).map_err(|e| format!("{}: {e}", pcm_path.display()))?;
    let num_samples = (meta.len() / 4) as usize;
    if num_samples == 0 {
        let _ = fs::remove_file(&pcm_path);
        return Err("FFmpeg produced an empty PCM file.".to_string());
    }

    let _ = tx.send(ImportMsg::Progress {
        file: name.clone(),
        fraction: 0.5,
        message: format!("Decoded {} samples. Generating peaks...", num_samples),
    });

    let pcm_bytes = fs::read(&pcm_path).map_err(|e| format!("{}: {e}", pcm_path.display()))?;
    let pcm: &[f32] = bytemuck::cast_slice(&pcm_bytes);
    let pcm = &pcm[..num_samples.min(pcm.len())];

    write_peaks(pcm, &peak_path, rate)?;

    let _ = tx.send(ImportMsg::Progress {
        file: name.clone(),
        fraction: 0.95,
        message: "Finalizing...".to_string(),
    });

    Ok(Source::new(
        id,
        name,
        input.to_path_buf(),
        pcm_path,
        peak_path,
        rate,
        num_samples,
    ))
}

pub fn start_import(
    ffmpeg_bin: String,
    cache_dir: PathBuf,
    rate: u32,
    files: Vec<PathBuf>,
) -> Receiver<ImportMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for f in files {
            let label = f
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| f.display().to_string());
            let _ = tx.send(ImportMsg::Progress {
                file: label.clone(),
                fraction: 0.0,
                message: "Queued...".to_string(),
            });
            match import_file(&ffmpeg_bin, &cache_dir, rate, &f, &tx) {
                Ok(src) => {
                    let _ = tx.send(ImportMsg::FileDone { source: src });
                }
                Err(err) => {
                    let _ = tx.send(ImportMsg::Failed {
                        file: label,
                        error: err,
                    });
                }
            }
        }
        let _ = tx.send(ImportMsg::AllDone);
    });
    rx
}