//! Time/sample conversions and the digit layout used by the Audacity-style
//! `00:00:00.000` displays.
//!
//! A `Cell` is one character of the display. Digits carry a `weight`: how many
//! samples one unit of that digit position represents. That single number is
//! enough to (a) read each digit for painting, (b) increment/decrement it with
//! the mouse wheel and (c) let the user type a digit in place.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimeFormat {
    #[default]
    HmsMillis,
    Samples,
    FilmFrames,
    NtscFrames,
    PalFrames,
}

impl TimeFormat {
    pub const ALL: [TimeFormat; 5] = [
        TimeFormat::HmsMillis,
        TimeFormat::Samples,
        TimeFormat::FilmFrames,
        TimeFormat::NtscFrames,
        TimeFormat::PalFrames,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TimeFormat::HmsMillis => "hh:mm:ss + milliseconds",
            TimeFormat::Samples => "samples",
            TimeFormat::FilmFrames => "film frames (24 fps)",
            TimeFormat::NtscFrames => "NTSC frames (29.97 fps)",
            TimeFormat::PalFrames => "PAL frames (25 fps)",
        }
    }

    pub fn fps(self) -> Option<f64> {
        match self {
            TimeFormat::HmsMillis | TimeFormat::Samples => None,
            TimeFormat::FilmFrames => Some(24.0),
            TimeFormat::NtscFrames => Some(29.97),
            TimeFormat::PalFrames => Some(25.0),
        }
    }

    pub fn text(self, samples: i64, rate: u32) -> String {
        cells(self, samples, rate).iter().map(|c| c.ch).collect()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Cell {
    pub ch: char,
    /// Samples represented by one unit of this digit (0.0 for separators).
    pub weight: f64,
}

impl Cell {
    pub fn is_digit(&self) -> bool {
        self.ch.is_ascii_digit()
    }
}

fn sep(ch: char) -> Cell {
    Cell { ch, weight: 0.0 }
}

/// Number of decimal digits needed to write `value` (at least 1).
fn digit_count(value: i64) -> usize {
    let mut v = value.max(0);
    let mut n = 1;
    while v >= 10 {
        v /= 10;
        n += 1;
    }
    n
}

/// Pushes `value` zero-padded to `width` digits.
/// `unit` is the weight of the least significant digit, in samples.
fn push_number(out: &mut Vec<Cell>, value: i64, width: usize, unit: f64) {
    let text = format!("{:0width$}", value.max(0), width = width);
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    for (i, ch) in chars.into_iter().enumerate() {
        let power = (len - 1 - i) as i32;
        let weight = unit * 10f64.powi(power);
        out.push(Cell { ch, weight });
    }
}

/// Builds the complete character layout of a time display.
pub fn cells(format: TimeFormat, samples: i64, rate: u32) -> Vec<Cell> {
    let sr = rate.max(1) as f64;
    let samples = samples.max(0);
    let mut out = Vec::with_capacity(16);

    match format {
        TimeFormat::HmsMillis => {
            let total_ms = (samples as f64 / sr * 1000.0).floor() as i64;
            let hours = total_ms / 3_600_000;
            let minutes = (total_ms / 60_000) % 60;
            let seconds = (total_ms / 1_000) % 60;
            let millis = total_ms % 1_000;

            push_number(&mut out, hours, digit_count(hours).max(2), 3600.0 * sr);
            out.push(sep(':'));
            push_number(&mut out, minutes, 2, 60.0 * sr);
            out.push(sep(':'));
            push_number(&mut out, seconds, 2, sr);
            out.push(sep('.'));
            push_number(&mut out, millis, 3, sr / 1000.0);
        }
        TimeFormat::Samples => {
            let width = digit_count(samples).max(12);
            push_number(&mut out, samples, width, 1.0);
        }
        TimeFormat::FilmFrames | TimeFormat::NtscFrames | TimeFormat::PalFrames => {
            let fps = format.fps().unwrap_or(25.0);
            let nominal = fps.round() as i64; // 24, 30, 25
            let frame_weight = sr / fps;

            let total_frames = (samples as f64 / sr * fps).floor() as i64;
            let frames = total_frames % nominal;
            let total_seconds = total_frames / nominal;
            let seconds = total_seconds % 60;
            let minutes = (total_seconds / 60) % 60;
            let hours = total_seconds / 3600;

            push_number(&mut out, hours, digit_count(hours).max(2), 3600.0 * nominal as f64 * frame_weight);
            out.push(sep(':'));
            push_number(&mut out, minutes, 2, 60.0 * nominal as f64 * frame_weight);
            out.push(sep(':'));
            push_number(&mut out, seconds, 2, nominal as f64 * frame_weight);
            out.push(sep(':'));
            push_number(&mut out, frames, 2, frame_weight);
        }
    }

    out
}

/// Changes one digit of `samples` in place, keeping the value inside `min..=max`.
pub fn set_digit(samples: &mut i64, weight: f64, digit: i64, min: i64, max: i64) {
    if weight <= 0.0 {
        return;
    }
    let current = ((*samples as f64 / weight).floor() as i64).rem_euclid(10);
    let delta = digit.clamp(0, 9) - current;
    let updated = (*samples as f64 + delta as f64 * weight).round() as i64;
    *samples = updated.clamp(min, max);
}

/// Adds (or subtracts) one unit of the digit position.
pub fn step_digit(samples: &mut i64, weight: f64, steps: i64, min: i64, max: i64) {
    if weight <= 0.0 {
        return;
    }
    let updated = (*samples as f64 + steps as f64 * weight).round() as i64;
    *samples = updated.clamp(min, max);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hms_layout_is_twelve_chars() {
        let text = TimeFormat::HmsMillis.text(0, 48_000);
        assert_eq!(text, "00:00:00.000");
        assert_eq!(text.chars().count(), 12);
    }

    #[test]
    fn hms_roundtrip() {
        let rate: u32 = 48_000;
        let samples = (1 * 3600 + 2 * 60 + 3) * rate as i64 + rate as i64 / 2;
        let text = TimeFormat::HmsMillis.text(samples, rate);
        assert_eq!(text, "01:02:03.500");
    }

    #[test]
    fn editing_a_digit_updates_samples() {
        let rate: u32 = 48_000;
        let mut samples = 0i64;
        // Weight of the "seconds" digit is exactly one second.
        set_digit(&mut samples, rate as f64, 7, 0, i64::MAX);
        assert_eq!(samples, 7 * rate as i64);
    }
}
