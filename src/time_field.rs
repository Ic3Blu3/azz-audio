//! Audacity-style editable time display.
//!
//! Click a digit to select it, type digits to overwrite it, use the mouse wheel
//! over a digit to increment/decrement it, and right-click for the time-format
//! menu.

use egui::{
    Align2, Color32, FontId, Id, Key, Rect, Response, Sense, Stroke, StrokeKind, Ui, Widget, pos2,
    vec2,
};

use crate::theme;
use crate::timefmt::{self, Cell, TimeFormat};

const PADDING_X: f32 = 4.0;
const HEIGHT: f32 = 22.0;
const SCROLL_STEP: f32 = 24.0;

/// Per-field UI state that must survive between frames.
#[derive(Debug, Clone, Default)]
pub struct FieldState {
    /// Index into the cell layout of the currently selected digit.
    pub cursor: Option<usize>,
    /// Accumulator for smooth scrolling.
    scroll_acc: f32,
}

pub struct TimeField<'a> {
    pub id: Id,
    pub value: &'a mut i64,
    pub sample_rate: u32,
    pub format: &'a mut TimeFormat,
    pub state: &'a mut FieldState,
    pub enabled: bool,
    pub tooltip: &'a str,
    pub min: i64,
    pub max: i64,
}

impl TimeField<'_> {
    fn digit_at(cells: &[Cell], char_index: usize) -> Option<usize> {
        if cells.get(char_index).map(|c| c.is_digit()).unwrap_or(false) {
            return Some(char_index);
        }
        // Snap to the closest digit (prefer the one on the left).
        (0..char_index)
            .rev()
            .find(|&i| cells[i].is_digit())
            .or_else(|| (char_index + 1..cells.len()).find(|&i| cells[i].is_digit()))
    }

    fn next_digit(cells: &[Cell], from: usize) -> usize {
        (from + 1..cells.len())
            .find(|&i| cells[i].is_digit())
            .unwrap_or(from)
    }

    fn prev_digit(cells: &[Cell], from: usize) -> usize {
        (0..from)
            .rev()
            .find(|&i| cells[i].is_digit())
            .unwrap_or(from)
    }
}

impl Widget for TimeField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let TimeField {
            id,
            value,
            sample_rate,
            format,
            state,
            enabled,
            tooltip,
            min,
            max,
        } = self;

        let cells = timefmt::cells(*format, *value, sample_rate);
        let font = FontId::monospace(15.0);

        // Measure a monospace digit so every cell has an identical width.
        let measure = ui
            .painter()
            .layout_no_wrap("0000000000".to_owned(), font.clone(), theme::TEXT);
        let char_w = (measure.size().x / 10.0).max(1.0);
        let width = char_w * cells.len() as f32 + PADDING_X * 2.0;

        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, HEIGHT), sense);

        let has_focus = ui.ctx().memory(|m| m.has_focus(id));
        let mut changed = false;

        let painter = ui.painter();
        let bg = if enabled {
            Color32::WHITE
        } else {
            Color32::from_rgb(0xEE, 0xEE, 0xEE)
        };
        painter.rect_filled(rect, 1.0, Color32::from_rgb(0xBF, 0xBF, 0xBF));
        let inner = rect.shrink(1.0);
        painter.rect_filled(inner, 1.0, bg);
        painter.rect_stroke(
            rect,
            1.0,
            Stroke::new(
                1.0,
                if has_focus && enabled {
                    theme::SELECTION
                } else {
                    theme::BORDER_DARK
                },
            ),
            StrokeKind::Inside,
        );

        let content_left = inner.left() + PADDING_X;
        let cell_rect = |i: usize| {
            Rect::from_min_size(
                pos2(content_left + char_w * i as f32, inner.top()),
                vec2(char_w, inner.height()),
            )
        };

        // Which digit is under the mouse?
        let hovered_digit = response.hover_pos().and_then(|p| {
            if !inner.contains(p) {
                return None;
            }
            let idx = ((p.x - content_left) / char_w).floor().max(0.0) as usize;
            Self::digit_at(&cells, idx.min(cells.len().saturating_sub(1)))
        });

        // ---- Mouse: select a digit ----------------------------------------
        if enabled && response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let idx = ((pos.x - content_left) / char_w).floor().max(0.0) as usize;
                state.cursor = Self::digit_at(&cells, idx.min(cells.len().saturating_sub(1)));
                response.request_focus();
            }
        }

        // ---- Mouse wheel: increment / decrement ---------------------------
        if enabled && response.hovered() {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy != 0.0 {
                state.scroll_acc += dy;
                let steps = (state.scroll_acc / SCROLL_STEP).trunc();
                if steps != 0.0 {
                    state.scroll_acc -= steps * SCROLL_STEP;
                    if let Some(idx) = hovered_digit.or(state.cursor) {
                        timefmt::step_digit(
                            value,
                            cells[idx].weight,
                            steps as i64,
                            min,
                            max,
                        );
                        state.cursor = Some(idx);
                        changed = true;
                    }
                }
            }
        }

        // ---- Keyboard ------------------------------------------------------
        if enabled && has_focus {
            let events = ui.input(|i| i.events.clone());
            let mut cursor = state.cursor.unwrap_or_else(|| {
                cells
                    .iter()
                    .rposition(|c| c.is_digit())
                    .unwrap_or(0)
            });
            for event in events {
                match event {
                    egui::Event::Text(text) => {
                        for ch in text.chars() {
                            if let Some(d) = ch.to_digit(10) {
                                if let Some(idx) = Self::digit_at(&cells, cursor) {
                                    timefmt::set_digit(
                                        value,
                                        cells[idx].weight,
                                        d as i64,
                                        min,
                                        max,
                                    );
                                    cursor = Self::next_digit(&cells, idx);
                                    changed = true;
                                }
                            }
                        }
                    }
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        if modifiers.command {
                            continue;
                        }
                        match key {
                            Key::ArrowLeft => cursor = Self::prev_digit(&cells, cursor),
                            Key::ArrowRight => cursor = Self::next_digit(&cells, cursor),
                            Key::ArrowUp | Key::ArrowDown => {
                                let delta = if key == Key::ArrowUp { 1 } else { -1 };
                                if let Some(idx) = Self::digit_at(&cells, cursor) {
                                    timefmt::step_digit(
                                        value,
                                        cells[idx].weight,
                                        delta,
                                        min,
                                        max,
                                    );
                                    changed = true;
                                }
                            }
                            Key::Backspace => {
                                if let Some(idx) = Self::digit_at(&cells, cursor) {
                                    timefmt::set_digit(value, cells[idx].weight, 0, min, max);
                                    cursor = Self::prev_digit(&cells, idx);
                                    changed = true;
                                }
                            }
                            Key::Delete => {
                                if let Some(idx) = Self::digit_at(&cells, cursor) {
                                    timefmt::set_digit(value, cells[idx].weight, 0, min, max);
                                    changed = true;
                                }
                            }
                            Key::Escape | Key::Enter | Key::Tab => {
                                response.surrender_focus();
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            state.cursor = Some(cursor);
        }

        // Rebuild after edits so the painted text is always current.
        let cells = timefmt::cells(*format, *value, sample_rate);
        let painter = ui.painter();

        for (i, cell) in cells.iter().enumerate() {
            let r = cell_rect(i);
            let selected = has_focus && state.cursor == Some(i) && cell.is_digit();
            let hovered = enabled && hovered_digit == Some(i) && cell.is_digit();

            if selected {
                painter.rect_filled(r.shrink2(vec2(1.0, 2.0)), 1.0, theme::SELECTION);
            } else if hovered {
                painter.rect_filled(
                    r.shrink2(vec2(1.0, 2.0)),
                    1.0,
                    Color32::from_rgb(0xD5, 0xDF, 0xF5),
                );
            }

            let color = if !enabled {
                theme::TEXT_DISABLED
            } else if selected {
                Color32::WHITE
            } else if cell.is_digit() {
                theme::TEXT
            } else {
                theme::TEXT_WEAK
            };

            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                cell.ch.to_string(),
                font.clone(),
                color,
            );
        }

        // Caret underline under the selected digit.
        if has_focus && enabled {
            if let Some(idx) = state.cursor {
                if let Some(cell) = cells.get(idx) {
                    if cell.is_digit() {
                        let r = cell_rect(idx);
                        painter.line_segment(
                            [r.left_bottom(), r.right_bottom()],
                            Stroke::new(2.0, theme::SELECTION),
                        );
                    }
                }
            }
        }

        // ---- Time format context menu --------------------------------------
        response.context_menu(|ui| {
            ui.label(egui::RichText::new("Time format").strong());
            ui.separator();
            for fmt in TimeFormat::ALL {
                if ui
                    .radio_value(format, fmt, fmt.label())
                    .clicked()
                {
                    ui.close();
                }
            }
        });

        if changed {
            response.mark_changed();
        }

        if tooltip.is_empty() {
            response
        } else {
            response.on_hover_text(tooltip)
        }
    }
}
