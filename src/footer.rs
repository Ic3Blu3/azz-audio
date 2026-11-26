//! Audacity-style footer: Project Rate, Snap-To, Audio Position and the
//! two-way synchronized Selection toolbar.

use egui::{Id, Ui};

use crate::config::{Config, PROJECT_RATES, SelectionMode, SnapTo};
use crate::time_field::{FieldState, TimeField};
use crate::timeline::TimelineState;

#[derive(Default)]
pub struct FooterState {
    pub position: FieldState,
    pub first: FieldState,
    pub second: FieldState,
}

const FIELD_TOOLTIP: &str =
    "Click a digit and type, use the mouse wheel over a digit, or right-click to change the time format";

/// Draws the footer. Returns `true` if the project rate, selection, playhead or
/// a setting changed.
pub fn show(
    ui: &mut Ui,
    config: &mut Config,
    footer: &mut FooterState,
    timeline: &mut TimelineState,
) -> bool {
    let mut changed = false;
    let rate = config.project_rate;
    let max_sample = timeline.project_len.max(1);

    // ---- Row 1: rate, snap, audio position ---------------------------------
    ui.horizontal(|ui| {
        ui.label("Project Rate (Hz):");
        egui::ComboBox::from_id_salt("project_rate_combo")
            .width(78.0)
            .selected_text(rate.to_string())
            .show_ui(ui, |ui| {
                for option in PROJECT_RATES {
                    if ui
                        .selectable_value(&mut config.project_rate, option, option.to_string())
                        .clicked()
                    {
                        changed = true;
                    }
                }
            });

        ui.separator();

        ui.label("Snap-To:");
        egui::ComboBox::from_id_salt("snap_to_combo")
            .width(96.0)
            .selected_text(config.snap_to.label())
            .show_ui(ui, |ui| {
                for option in SnapTo::ALL {
                    if ui
                        .selectable_value(&mut config.snap_to, option, option.label())
                        .clicked()
                    {
                        changed = true;
                    }
                }
            });

        ui.separator();

        ui.label("Audio Position:");
        let mut position = timeline.playhead;
        let response = ui.add(TimeField {
            id: Id::unique("footer_position"),
            value: &mut position,
            sample_rate: rate,
            format: &mut config.time_format,
            state: &mut footer.position,
            enabled: true,
            tooltip: FIELD_TOOLTIP,
            min: 0,
            max: max_sample,
        });
        if response.changed() {
            timeline.playhead = position.clamp(0, max_sample);
            changed = true;
        }
    });

    if config.project_rate != rate {
        timeline.set_rate(config.project_rate);
        changed = true;
    }

    // ---- Row 2: selection toolbar ------------------------------------------
    let (sel_start, sel_end) = timeline.selection();
    let sel_len = (sel_end - sel_start).max(0);

    let (label1, label2) = config.selection_mode.field_labels();
    let (value1, value2) = match config.selection_mode {
        SelectionMode::StartEnd => (sel_start, sel_end),
        SelectionMode::StartLength => (sel_start, sel_len),
        SelectionMode::EndLength => (sel_end, sel_len),
        SelectionMode::CenterLength => ((sel_start + sel_end) / 2, sel_len),
    };

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Selection").strong());
        egui::ComboBox::from_id_salt("selection_mode_combo")
            .width(228.0)
            .selected_text(config.selection_mode.label())
            .show_ui(ui, |ui| {
                for option in SelectionMode::ALL {
                    if ui
                        .selectable_value(&mut config.selection_mode, option, option.label())
                        .clicked()
                    {
                        changed = true;
                    }
                }
            });

        ui.separator();

        let mut first = value1;
        let mut second = value2;

        ui.add_sized([54.0, 20.0], egui::Label::new(label1));
        let first_response = ui.add(TimeField {
            id: Id::unique("footer_selection_first"),
            value: &mut first,
            sample_rate: rate,
            format: &mut config.time_format,
            state: &mut footer.first,
            enabled: true,
            tooltip: FIELD_TOOLTIP,
            min: 0,
            max: max_sample,
        });

        ui.add_space(6.0);
        ui.add_sized([54.0, 20.0], egui::Label::new(label2));
        let second_response = ui.add(TimeField {
            id: Id::unique("footer_selection_second"),
            value: &mut second,
            sample_rate: rate,
            format: &mut config.time_format,
            state: &mut footer.second,
            enabled: true,
            tooltip: FIELD_TOOLTIP,
            min: 0,
            max: max_sample,
        });

        if first_response.changed() || second_response.changed() {
            let max = timeline.project_len.max(0);
            match config.selection_mode {
                SelectionMode::StartEnd => {
                    let a = first.clamp(0, max);
                    let b = second.clamp(0, max);
                    timeline.set_selection(a.min(b), a.max(b));
                }
                SelectionMode::StartLength => {
                    let start = first.clamp(0, max);
                    let len = second.max(0);
                    timeline.set_selection(start, (start + len).min(max));
                }
                SelectionMode::EndLength => {
                    let end = first.clamp(0, max);
                    let len = second.max(0);
                    timeline.set_selection((end - len).max(0), end);
                }
                SelectionMode::CenterLength => {
                    let center = first.clamp(0, max);
                    let len = second.max(0);
                    let start = (center - len / 2).max(0);
                    timeline.set_selection(start, (start + len).min(max));
                }
            }
            changed = true;
        }

        ui.separator();
        let duration_text = format!(
            "Duration: {}",
            crate::timefmt::TimeFormat::HmsMillis.text(sel_len, rate)
        );
        ui.label(egui::RichText::new(duration_text).color(crate::theme::TEXT_WEAK).size(11.5));
    });

    changed
}
