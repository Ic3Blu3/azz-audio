//! Hand-drawn vector icons so the app keeps the classic Audacity look
//! without shipping bitmap assets.

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Record,
    SkipStart,
    SkipEnd,
    Loop,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Cut,
    Copy,
    Paste,
    Undo,
    Redo,
    Split,
    Trim,
    Silence,
    SelectTool,
    Envelope,
    Draw,
    MultiTool,
    TimeShift,
    Spectrogram,
}

/// Square toolbar button with a vector icon.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    color: Color32,
    enabled: bool,
    active: bool,
    tooltip: &str,
) -> Response {
    let size = vec2(30.0, 26.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if !enabled {
        theme::TOOLBAR_BG
    } else if pressed {
        Color32::from_rgb(0xC0, 0xC0, 0xC0)
    } else if active {
        Color32::from_rgb(0xD6, 0xDE, 0xEC)
    } else if response.hovered() {
        Color32::from_rgb(0xF3, 0xF3, 0xF3)
    } else {
        theme::TOOLBAR_BG
    };
    let border = if active {
        theme::SELECTION
    } else if response.hovered() && enabled {
        theme::BORDER_DARK
    } else {
        theme::BORDER
    };

    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, fill);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let icon_color = if enabled { color } else { theme::TEXT_DISABLED };
    draw(painter, rect.shrink(6.0), icon, icon_color);

    response
        .clone()
        .on_hover_text(tooltip)
        .on_hover_cursor(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Default
        });

    response
}

/// Plain text button with the toolbar look (used for a few tools).
pub fn text_button(ui: &mut Ui, label: &str, enabled: bool, active: bool, tooltip: &str) -> Response {
    let text_color = if enabled { theme::TEXT } else { theme::TEXT_DISABLED };
    let mut button = egui::Button::new(egui::RichText::new(label).color(text_color).size(12.0))
        .min_size(vec2(30.0, 26.0))
        .corner_radius(2.0);
    if active {
        button = button.fill(Color32::from_rgb(0xD6, 0xDE, 0xEC));
    }
    let response = ui.add_enabled(enabled, button).on_hover_text(tooltip);
    response
}

fn arrow_head(painter: &Painter, tip: Pos2, dir: Vec2, size: f32, stroke: Stroke) {
    let dir = dir.normalized();
    let perp = vec2(-dir.y, dir.x);
    painter.line_segment([tip, tip - dir * size + perp * size * 0.6], stroke);
    painter.line_segment([tip, tip - dir * size - perp * size * 0.6], stroke);
}

fn arc(center: Pos2, radius: f32, start_deg: f32, end_deg: f32, steps: usize) -> Vec<Pos2> {
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = (start_deg + (end_deg - start_deg) * t).to_radians();
        points.push(center + vec2(angle.cos(), angle.sin()) * radius);
    }
    points
}

fn polyline(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
    painter.add(Shape::line(points, stroke));
}

pub fn draw(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let w = rect.width();
    let h = rect.height();
    let m = w.min(h);
    let stroke = Stroke::new(1.6, color);

    match icon {
        Icon::Play => {
            let points = vec![
                pos2(rect.left() + w * 0.18, rect.top()),
                pos2(rect.right(), c.y),
                pos2(rect.left() + w * 0.18, rect.bottom()),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Pause => {
            let bar_w = w * 0.26;
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.left() + w * 0.14, rect.top()), vec2(bar_w, h)),
                0.0,
                color,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(rect.right() - w * 0.14 - bar_w, rect.top()),
                    vec2(bar_w, h),
                ),
                0.0,
                color,
            );
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_center_size(c, vec2(w * 0.74, h * 0.74)),
                1.0,
                color,
            );
        }
        Icon::Record => {
            painter.circle_filled(c, m * 0.40, color);
        }
        Icon::SkipStart => {
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.left(), rect.top()), vec2(w * 0.14, h)),
                0.0,
                color,
            );
            let points = vec![
                pos2(rect.right(), rect.top()),
                pos2(rect.left() + w * 0.24, c.y),
                pos2(rect.right(), rect.bottom()),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::SkipEnd => {
            let points = vec![
                pos2(rect.left(), rect.top()),
                pos2(rect.right() - w * 0.24, c.y),
                pos2(rect.left(), rect.bottom()),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(rect.right() - w * 0.14, rect.top()),
                    vec2(w * 0.14, h),
                ),
                0.0,
                color,
            );
        }
        Icon::Loop => {
            painter.circle_stroke(c, m * 0.34, stroke);
            arrow_head(
                painter,
                pos2(c.x + m * 0.20, c.y - m * 0.32),
                vec2(-0.4, -1.0),
                m * 0.26,
                stroke,
            );
        }
        Icon::ZoomIn | Icon::ZoomOut | Icon::ZoomFit => {
            let circle_c = pos2(c.x - w * 0.06, c.y - h * 0.08);
            let radius = m * 0.30;
            painter.circle_stroke(circle_c, radius, stroke);
            painter.line_segment(
                [
                    circle_c + vec2(radius * 0.72, radius * 0.72),
                    rect.right_bottom() - vec2(w * 0.02, h * 0.02),
                ],
                Stroke::new(2.0, color),
            );
            match icon {
                Icon::ZoomIn => {
                    painter.line_segment(
                        [
                            circle_c - vec2(radius * 0.5, 0.0),
                            circle_c + vec2(radius * 0.5, 0.0),
                        ],
                        stroke,
                    );
                    painter.line_segment(
                        [
                            circle_c - vec2(0.0, radius * 0.5),
                            circle_c + vec2(0.0, radius * 0.5),
                        ],
                        stroke,
                    );
                }
                Icon::ZoomOut => {
                    painter.line_segment(
                        [
                            circle_c - vec2(radius * 0.5, 0.0),
                            circle_c + vec2(radius * 0.5, 0.0),
                        ],
                        stroke,
                    );
                }
                _ => {
                    painter.line_segment(
                        [
                            circle_c - vec2(radius * 0.5, 0.0),
                            circle_c + vec2(radius * 0.5, 0.0),
                        ],
                        stroke,
                    );
                    arrow_head(painter, circle_c - vec2(radius * 0.5, 0.0), vec2(-1.0, 0.0), radius * 0.45, stroke);
                    arrow_head(painter, circle_c + vec2(radius * 0.5, 0.0), vec2(1.0, 0.0), radius * 0.45, stroke);
                }
            }
        }
        Icon::Cut => {
            painter.line_segment(
                [
                    pos2(rect.left() + w * 0.1, rect.top() + h * 0.08),
                    pos2(rect.right() - w * 0.22, rect.bottom() - h * 0.30),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(rect.right() - w * 0.1, rect.top() + h * 0.08),
                    pos2(rect.left() + w * 0.22, rect.bottom() - h * 0.30),
                ],
                stroke,
            );
            painter.circle_stroke(
                pos2(rect.left() + w * 0.20, rect.bottom() - h * 0.12),
                m * 0.12,
                stroke,
            );
            painter.circle_stroke(
                pos2(rect.right() - w * 0.20, rect.bottom() - h * 0.12),
                m * 0.12,
                stroke,
            );
        }
        Icon::Copy => {
            let back = Rect::from_min_size(
                pos2(rect.left() + w * 0.05, rect.top() + h * 0.05),
                vec2(w * 0.62, h * 0.62),
            );
            let front = Rect::from_min_size(
                pos2(rect.left() + w * 0.33, rect.top() + h * 0.33),
                vec2(w * 0.62, h * 0.62),
            );
            painter.rect_stroke(back, 1.0, stroke, StrokeKind::Inside);
            painter.rect_filled(front, 1.0, theme::TOOLBAR_BG);
            painter.rect_stroke(front, 1.0, stroke, StrokeKind::Inside);
        }
        Icon::Paste => {
            let board = Rect::from_min_size(
                pos2(rect.left() + w * 0.14, rect.top() + h * 0.10),
                vec2(w * 0.72, h * 0.86),
            );
            painter.rect_filled(board, 1.0, theme::TOOLBAR_BG);
            painter.rect_stroke(board, 1.0, stroke, StrokeKind::Inside);
            let tab = Rect::from_center_size(
                pos2(c.x, rect.top() + h * 0.10),
                vec2(w * 0.34, h * 0.18),
            );
            painter.rect_filled(tab, 1.0, color);
            painter.line_segment(
                [
                    pos2(board.left() + w * 0.14, board.center().y),
                    pos2(board.right() - w * 0.14, board.center().y),
                ],
                stroke,
            );
        }
        Icon::Undo | Icon::Redo => {
            let is_undo = icon == Icon::Undo;
            let arc_points = if is_undo {
                arc(pos2(c.x, c.y + h * 0.12), m * 0.34, 200.0, 340.0, 24)
            } else {
                arc(pos2(c.x, c.y + h * 0.12), m * 0.34, 200.0, 40.0, 24)
            };
            let tip = if is_undo {
                arc_points[0]
            } else {
                *arc_points.last().unwrap()
            };
            polyline(painter, arc_points, stroke);
            let dir = if is_undo {
                vec2(-1.0, 0.35)
            } else {
                vec2(1.0, -0.35)
            };
            arrow_head(painter, tip, dir, m * 0.24, stroke);
        }
        Icon::Split => {
            let gap = w * 0.06;
            painter.line_segment(
                [pos2(c.x, rect.top()), pos2(c.x, rect.bottom())],
                Stroke::new(1.2, color),
            );
            let left = vec![
                pos2(rect.left(), rect.top()),
                pos2(c.x - gap, c.y),
                pos2(rect.left(), rect.bottom()),
            ];
            let right = vec![
                pos2(rect.right(), rect.top()),
                pos2(c.x + gap, c.y),
                pos2(rect.right(), rect.bottom()),
            ];
            painter.add(Shape::convex_polygon(left, color, Stroke::NONE));
            painter.add(Shape::convex_polygon(right, color, Stroke::NONE));
        }
        Icon::Trim => {
            painter.line_segment(
                [pos2(rect.left(), rect.top()), pos2(rect.left(), rect.bottom())],
                Stroke::new(2.0, color),
            );
            painter.line_segment(
                [
                    pos2(rect.right(), rect.top()),
                    pos2(rect.right(), rect.bottom()),
                ],
                Stroke::new(2.0, color),
            );
            arrow_head(painter, pos2(c.x - w * 0.06, c.y), vec2(-1.0, 0.0), m * 0.3, stroke);
            arrow_head(painter, pos2(c.x + w * 0.06, c.y), vec2(1.0, 0.0), m * 0.3, stroke);
        }
        Icon::Silence => {
            painter.line_segment(
                [
                    pos2(rect.left(), c.y),
                    pos2(rect.right(), c.y),
                ],
                Stroke::new(2.0, color),
            );
            for i in 1..4 {
                let x = rect.left() + w * (i as f32 / 4.0);
                painter.line_segment(
                    [pos2(x, c.y - h * 0.22), pos2(x, c.y + h * 0.22)],
                    Stroke::new(1.2, color),
                );
            }
        }
        Icon::SelectTool => {
            painter.line_segment(
                [pos2(c.x, rect.top() + h * 0.06), pos2(c.x, rect.bottom() - h * 0.06)],
                Stroke::new(1.8, color),
            );
            painter.line_segment(
                [
                    pos2(c.x - w * 0.22, rect.top() + h * 0.06),
                    pos2(c.x + w * 0.22, rect.top() + h * 0.06),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - w * 0.22, rect.bottom() - h * 0.06),
                    pos2(c.x + w * 0.22, rect.bottom() - h * 0.06),
                ],
                stroke,
            );
        }
        Icon::Envelope => {
            polyline(
                painter,
                vec![
                    pos2(rect.left(), c.y),
                    pos2(rect.left() + w * 0.2, rect.top() + h * 0.2),
                    pos2(rect.left() + w * 0.5, rect.bottom() - h * 0.2),
                    pos2(rect.left() + w * 0.8, rect.top() + h * 0.3),
                    pos2(rect.right(), c.y),
                ],
                stroke,
            );
            painter.circle_filled(pos2(rect.left() + w * 0.2, rect.top() + h * 0.2), m * 0.08, color);
            painter.circle_filled(pos2(rect.left() + w * 0.5, rect.bottom() - h * 0.2), m * 0.08, color);
            painter.circle_filled(pos2(rect.left() + w * 0.8, rect.top() + h * 0.3), m * 0.08, color);
        }
        Icon::Draw => {
            let points = vec![
                pos2(rect.left() + w * 0.05, rect.bottom() - h * 0.15),
                pos2(rect.left() + w * 0.18, rect.bottom()),
                pos2(rect.left() + w * 0.30, rect.bottom() - h * 0.35),
                pos2(rect.right() - w * 0.10, rect.top() + h * 0.12),
                pos2(rect.right() - w * 0.28, rect.top() + h * 0.02),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(rect.left() + w * 0.30, rect.bottom() - h * 0.35),
                    pos2(rect.left() + w * 0.18, rect.bottom()),
                    pos2(rect.left() + w * 0.05, rect.bottom() - h * 0.15),
                ],
                theme::TEXT_DISABLED,
                Stroke::NONE,
            ));
        }
        Icon::MultiTool => {
            let points = vec![
                pos2(rect.left() + w * 0.10, rect.top()),
                pos2(rect.left() + w * 0.10, rect.bottom() - h * 0.18),
                pos2(rect.left() + w * 0.38, rect.bottom() - h * 0.42),
                pos2(rect.left() + w * 0.56, rect.bottom()),
                pos2(rect.left() + w * 0.70, rect.bottom() - h * 0.10),
                pos2(rect.left() + w * 0.50, rect.bottom() - h * 0.50),
                pos2(rect.right(), rect.bottom() - h * 0.44),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::TimeShift => {
            painter.line_segment(
                [pos2(rect.left(), c.y), pos2(rect.right(), c.y)],
                Stroke::new(1.6, color),
            );
            arrow_head(painter, pos2(rect.left(), c.y), vec2(-1.0, 0.0), m * 0.22, stroke);
            arrow_head(painter, pos2(rect.right(), c.y), vec2(1.0, 0.0), m * 0.22, stroke);
            for i in 0..3 {
                let x = rect.left() + w * (0.3 + i as f32 * 0.2);
                painter.line_segment(
                    [pos2(x, c.y - h * 0.18), pos2(x, c.y + h * 0.18)],
                    Stroke::new(1.2, color),
                );
            }
        }
        Icon::Spectrogram => {
            for (i, frac) in [0.25f32, 0.55, 0.80, 0.45, 0.65].iter().enumerate() {
                let x = rect.left() + w * (0.08 + i as f32 * 0.20);
                let top = rect.bottom() - h * frac;
                painter.rect_filled(
                    Rect::from_min_max(pos2(x, top), pos2(x + w * 0.12, rect.bottom())),
                    0.0,
                    color,
                );
            }
        }
    }
}
