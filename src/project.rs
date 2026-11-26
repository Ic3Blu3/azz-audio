//! Project data model: sources, tracks, clips and the piece table.
//!
//! Stage 2 introduces the structures needed for non-destructive editing. Only
//! the read paths (import + waveform rendering) are wired up here; editing
//! operations (cut/split/drag/undo) arrive in Stage 3.

use bytemuck;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use memmap2::Mmap;

use crate::cache::PeakData;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub source_id: u64,
    pub timeline_start: i64,
    pub source_offset: i64,
    pub length: i64,
    pub speed_ratio: f64,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub id: u64,
    pub name: String,
    pub clips: Vec<Clip>,
    pub muted: bool,
    pub solo: bool,
}

impl Track {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: next_id(),
            name: name.into(),
            clips: Vec::new(),
            muted: false,
            solo: false,
        }
    }
}

pub struct Source {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub pcm_path: PathBuf,
    pub peak_path: PathBuf,
    pub sample_rate: u32,
    pub channels: u16,
    pub num_samples: usize,
    pub peaks: Option<PeakData>,
    pub pcm: Option<Mmap>,
    pub spectrogram_texture: Option<egui::TextureHandle>,
}

impl Source {
    pub fn new(
        id: u64,
        name: String,
        path: PathBuf,
        pcm_path: PathBuf,
        peak_path: PathBuf,
        sample_rate: u32,
        num_samples: usize,
    ) -> Self {
        Self {
            id,
            name,
            path,
            pcm_path,
            peak_path,
            sample_rate,
            channels: 1,
            num_samples,
            peaks: None,
            pcm: None,
            spectrogram_texture: None,
        }
    }

    pub fn pcm_samples(&self) -> &[f32] {
        match &self.pcm {
            Some(mmap) => bytemuck::cast_slice(mmap.as_ref()),
            None => &[],
        }
    }

    pub fn load_media(&mut self) {
        if self.peaks.is_none() {
            self.peaks = crate::cache::load_peaks(&self.peak_path);
        }
        if self.pcm.is_none() {
            if let Ok(file) = std::fs::File::open(&self.pcm_path) {
                if let Ok(mmap) = unsafe { Mmap::map(&file) } {
                    self.pcm = Some(mmap);
                }
            }
        }
    }
}

pub struct Project {
    pub rate: u32,
    pub sources: Vec<Source>,
    pub tracks: Vec<Track>,
}

impl Project {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            sources: Vec::new(),
            tracks: Vec::new(),
        }
    }

    pub fn source(&self, id: u64) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn source_mut(&mut self, id: u64) -> Option<&mut Source> {
        self.sources.iter_mut().find(|s| s.id == id)
    }


    pub fn project_len(&self) -> i64 {
        let mut max_end: i64 = 0;
        for track in &self.tracks {
            for clip in &track.clips {
                let end = clip.timeline_start + clip.length;
                if end > max_end {
                    max_end = end;
                }
            }
        }
        max_end
    }
}