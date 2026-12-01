//! The "snail": a logarithmic pitch spiral. Octaves wrap onto the same angle so
//! a pitch class always points the same direction; the radius grows by semitone.
//! Drawing is pure — it takes a `SpiralChart` snapshot plus the analysis settings
//! that shape contrast, and paints into the given `Ui`.

use eframe::egui::{
    self,
    Color32,
    FontId,
    Painter,
    Rect,
    Sense,
    Stroke,
    Ui,
    pos2,
    vec2,
};

use crate::audio::types::AnalysisSettings;
#[cfg(any(target_os = "android", test))]
use crate::audio::types::ResonatorReading;
use crate::ui::plot_text;
use crate::ui::tokens::color;
#[cfg(any(target_os = "android", test))]
use crate::ui::tokens::radius;

/// One frame's worth of data to render on the spiral, plus the cosmetic strings.
/// Borrows everything — the caller owns the audio reading it is sliced from.
pub struct SpiralChart<'a> {
    pub title:             &'a str,
    pub subtitle:          &'a str,
    pub spectrum:          Option<&'a [f32]>,
    pub waterfall:         &'a [Vec<f32>],
    pub note_labels:       &'a [String],
    pub active_note:       Option<&'a str>,
    pub waiting_message:   &'a str,
    pub empty_message:     &'a str,
    pub active_note_label: &'a str,
}

#[derive(Default)]
struct SpiralData<'a> {
    spectrum:    &'a [f32],
    waterfall:   &'a [Vec<f32>],
    note_labels: &'a [String],
    active_note: Option<&'a str>,
}

/// Default min-height floor below which the desktop spiral viz gets cramped
/// (matches bank/waterfall). Mobile passes a smaller floor so the snail fits
/// the leftover screen height instead of overflowing past the bottom edge.
pub const SPIRAL_MIN_HEIGHT: f32 = 376.0;

/// Baseline drawn diameter (`square`) at which the decorative sizes — pitch-label
/// font, note dots, active-note rings — were originally tuned. It equals the
/// viz square at `SPIRAL_MIN_HEIGHT` (376 − 44 top inset − 20 bottom inset = 312).
/// All cosmetic sizes are scaled by `square / SPIRAL_REFERENCE_SQUARE` so they
/// grow when the pane is stretched and shrink when it is squeezed, instead of
/// staying at a fixed pixel size that looks tiny when large and huge when small.
const SPIRAL_REFERENCE_SQUARE: f32 = 312.0;
/// The spiral's own curve — the path pitch travels along. File-local: it is this
/// chart's defining line, not shared chrome, and it sits deliberately brighter
/// than the `color::GRID_LINE_STRONG` rings it crosses.
const SPIRAL_CURVE: Color32 = Color32::from_rgb(76, 82, 90);

pub fn draw_spiral_chart(ui: &mut Ui, chart: SpiralChart<'_>, settings: &AnalysisSettings) {
    // Desktop tiles are "rubbery": no upper bound, so a divider drag stretches
    // the snail to fill the pane.
    draw_spiral_chart_sized(ui, chart, settings, SPIRAL_MIN_HEIGHT, f32::INFINITY);
}

/// Draw the spiral, clamping its allocated height to `[min_height, max_height]`.
///
/// The snail is a circle, so on a width-constrained surface (a phone) the height
/// must be capped to the available width — otherwise filling the leftover screen
/// height (which can be unbounded in some host uis) blows the circle far past the
/// bottom edge. Desktop passes `INFINITY` for `max_height` to stay rubbery.
pub fn draw_spiral_chart_sized(
    ui: &mut Ui,
    chart: SpiralChart<'_>,
    settings: &AnalysisSettings,
    min_height: f32,
    max_height: f32,
) {
    let available_size = ui.available_size_before_wrap();
    // clamp() requires min <= max; guard the (degenerate) very-narrow case.
    let height = available_size.y.clamp(min_height, max_height.max(min_height));
    let desired_size = vec2(available_size.x, height);
    let (rect, response) = ui.allocate_exact_size(desired_size, Sense::hover());
    // Named for accessibility (TalkBack reads the chart by its title instead of an
    // anonymous node) — and it is how a test finds where the chart landed.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, chart.title));
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 18.0, color::PLOT_BG);
    painter.rect_stroke(
        rect,
        18.0,
        Stroke::new(1.0_f32, color::PLOT_STROKE),
        egui::StrokeKind::Inside,
    );

    plot_text::draw_title(&painter, rect, chart.title, chart.subtitle);

    let viz_rect = Rect::from_min_max(
        pos2(rect.left() + 20.0, rect.top() + 44.0),
        pos2(rect.right() - 20.0, rect.bottom() - 20.0),
    );

    let Some(spectrum) = chart.spectrum else {
        plot_text::draw_hint(&painter, viz_rect, chart.waiting_message, 13.0, color::TEXT_HINT);
        return;
    };

    if spectrum.is_empty() || chart.note_labels.is_empty() {
        plot_text::draw_hint(&painter, viz_rect, chart.empty_message, 13.0, color::TEXT_HINT);
        return;
    }

    let data = SpiralData {
        spectrum,
        waterfall: chart.waterfall,
        note_labels: chart.note_labels,
        active_note: chart.active_note,
    };
    if let Some(active_note) = paint_spiral(&painter, viz_rect, data, settings, false) {
        painter.text(
            pos2(rect.left() + 14.0, rect.bottom() - 14.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{} {active_note}", chart.active_note_label),
            FontId::proportional(12.0),
            color::TEXT_ACTIVE_NOTE,
        );
    }
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn draw_mobile_chart(
    ui: &Ui,
    rect: Rect,
    reading: Option<&ResonatorReading>,
    settings: &AnalysisSettings,
) {
    ui.interact(rect, ui.scope_id().with("mobile_snail_chart"), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Resonator spiral"));
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        radius::PANEL,
        color::PANEL_FILL,
        Stroke::new(1.0, color::CARD_STROKE),
        egui::StrokeKind::Inside,
    );
    let data = reading.map_or_else(SpiralData::default, |reading| {
        SpiralData {
            spectrum:    &reading.spectrum,
            waterfall:   &reading.waterfall,
            note_labels: &reading.note_labels,
            active_note: None,
        }
    });
    let _ = paint_spiral(&painter, rect.shrink(10.0), data, settings, true);
}

fn paint_spiral<'a>(
    painter: &Painter,
    viz_rect: Rect,
    data: SpiralData<'a>,
    settings: &AnalysisSettings,
    mobile: bool,
) -> Option<&'a str> {
    let SpiralData {
        spectrum,
        waterfall,
        note_labels,
        active_note,
    } = data;
    let square = viz_rect.width().min(viz_rect.height());
    // Scale all fixed-pixel cosmetics (label fonts, dot radii, rings) with the
    // drawn diameter so they keep their proportions at any pane size. Clamped to
    // keep labels legible when tiny and not cartoonish when huge.
    let scale = (square / SPIRAL_REFERENCE_SQUARE).clamp(0.55, 3.0);
    let chart_rect = Rect::from_center_size(viz_rect.center(), vec2(square, square));
    let center = chart_rect.center();
    let inner_radius = square * 0.12;
    let label_size = if mobile {
        (18.0 * scale).clamp(14.0, 22.0)
    } else {
        18.0 * scale
    };
    let labels: [_; 12] = std::array::from_fn(|pitch_class| {
        painter.layout_no_wrap(
            settings.accidental.pitch_class_name(pitch_class).to_owned(),
            FontId::proportional(label_size),
            pitch_class_color(pitch_class),
        )
    });
    // A centered label extends past its spoke in both axes. Reserve the larger
    // half-extent so the whole label fits even on the chart's constrained axis.
    let label_extent = labels
        .iter()
        .map(|label| label.size().max_elem() * 0.5)
        .fold(0.0, f32::max);
    let label_gap = if mobile { label_extent + 5.0 } else { 20.0 * scale };
    let outer_radius = (square * 0.47)
        .min(square * 0.5 - label_gap - label_extent)
        .max(inner_radius);
    let (semitone_count, pitch_class_offset) = if note_labels.is_empty() {
        let bank = settings.resonator.bank_range();
        (bank.semitones() + 1, usize::from(bank.lo().as_u8() % 12))
    } else {
        (
            note_labels.len(),
            note_label_pitch_class(&note_labels[0]).unwrap_or(0),
        )
    };
    // The bins→semitone divisor must come from the length of the data actually
    // being drawn, not from a single per-frame count. A waterfall row can have
    // been captured at a different resolution than the live spectrum: toggling
    // Δφ reassign switches the resonator spiral between 5 and 8 bins/semitone
    // while the history keeps the older rows. A shared divisor would reinterpret
    // those stale rows at the wrong scale and splay them onto bogus radii.
    let live_bins_per_semitone = bins_per_semitone(spectrum.len(), semitone_count);
    let radius_step = if semitone_count > 1 {
        (outer_radius - inner_radius) / (semitone_count - 1) as f32
    } else {
        0.0
    };
    let active_index = active_note.and_then(|note| note_labels.iter().position(|label| label == note));

    painter.circle_filled(
        center,
        inner_radius * 0.82,
        Color32::from_rgba_unmultiplied(70, 106, 148, 26),
    );

    for ring in 0..=semitone_count.saturating_sub(1) / 12 {
        let radius = inner_radius + ring as f32 * radius_step * 12.0;
        painter.circle_stroke(
            center,
            radius.min(outer_radius),
            Stroke::new(1.0_f32, color::GRID_LINE_STRONG),
        );
    }

    for (pitch_class, label) in labels.into_iter().enumerate() {
        let angle = pitch_class_angle(pitch_class);
        let direction = vec2(angle.cos(), angle.sin());
        let label_pos = center + direction * (outer_radius + label_gap);
        let spoke_color = pitch_class_color(pitch_class);
        let spoke_stroke = if Some(pitch_class) == active_index.map(|index| (pitch_class_offset + index) % 12)
        {
            Stroke::new(1.6_f32, spoke_color)
        } else {
            Stroke::new(1.0_f32, color::GRID_LINE_STRONG)
        };

        painter.line_segment(
            [
                center + direction * inner_radius * 0.58,
                center + direction * outer_radius,
            ],
            spoke_stroke,
        );
        painter.galley(label_pos - label.size() * 0.5, label, spoke_color);
    }

    // Before the bank's first frame, sample the same guide curve at eight
    // points per semitone. Live bins and history keep their own resolutions.
    let (curve_points, curve_bins_per_semitone) = if spectrum.is_empty() {
        (8 * (semitone_count - 1) + 1, 8.0)
    } else {
        (spectrum.len(), live_bins_per_semitone)
    };
    let spiral_points: Vec<_> = (0..curve_points)
        .map(|index| {
            spiral_point_fractional(
                center,
                inner_radius,
                radius_step,
                index as f32 / curve_bins_per_semitone,
                pitch_class_offset as f32,
            )
        })
        .collect();
    painter.add(egui::Shape::line(
        spiral_points,
        Stroke::new(1.1_f32, SPIRAL_CURVE),
    ));

    for (history_index, row) in waterfall.iter().enumerate() {
        let age = history_index as f32 / waterfall.len() as f32;
        // Per-row divisor: this row may pre-date a resolution change, so its bins
        // are scaled by its own length — not the live spectrum's.
        let row_bins_per_semitone = bins_per_semitone(row.len(), semitone_count);
        let strengths = spiral_contrast_strengths(row, settings);
        for (note_index, intensity) in strengths.iter().copied().enumerate() {
            if intensity <= 0.0 {
                continue;
            }

            let semitone_position = note_index as f32 / row_bins_per_semitone;
            let pitch_class = (pitch_class_offset + semitone_position.floor() as usize) % 12;
            let position = spiral_point_fractional(
                center,
                inner_radius,
                radius_step,
                semitone_position,
                pitch_class_offset as f32,
            );
            let glow = (1.8 + intensity * 6.0 * (0.45 + age * 0.40)) * scale;
            painter.circle_filled(
                position,
                glow,
                spiral_note_color(pitch_class, intensity, 10 + (age * 28.0) as u8),
            );
        }
    }

    for (note_index, intensity) in spiral_contrast_strengths(spectrum, settings)
        .into_iter()
        .enumerate()
    {
        if intensity <= 0.0 {
            continue;
        }

        let semitone_position = note_index as f32 / live_bins_per_semitone;
        let pitch_class = (pitch_class_offset + semitone_position.floor() as usize) % 12;
        let position = spiral_point_fractional(
            center,
            inner_radius,
            radius_step,
            semitone_position,
            pitch_class_offset as f32,
        );
        let glow_radius = (3.0 + intensity * 8.0) * scale;
        let core_radius = (1.4 + intensity * 3.2) * scale;
        let color = pitch_class_color(pitch_class);

        painter.circle_filled(
            position,
            glow_radius,
            spiral_note_color(pitch_class, intensity, 28 + (intensity * 96.0) as u8),
        );
        painter.circle_filled(position, core_radius, color);
    }

    active_index.map(|active_index| {
        let active_position = spiral_point_fractional(
            center,
            inner_radius,
            radius_step,
            active_index as f32,
            pitch_class_offset as f32,
        );
        let active_color = pitch_class_color((pitch_class_offset + active_index) % 12);
        painter.circle_stroke(active_position, 11.0 * scale, Stroke::new(2.0_f32, active_color));
        painter.circle_stroke(
            active_position,
            17.0 * scale,
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(active_color.r(), active_color.g(), active_color.b(), 100),
            ),
        );
        note_labels[active_index].as_str()
    })
}

/// Angle of a pitch-class spoke. C sits at the top (-π/2) and the circle runs
/// clockwise through the 12 classes.
pub(crate) fn pitch_class_angle(pitch_class: usize) -> f32 {
    -std::f32::consts::FRAC_PI_2 + pitch_class as f32 * std::f32::consts::TAU / 12.0
}

/// Map a note label like "G#4"/"Bb5"/"C" to its pitch class 0..=11. Trailing
/// octave digits (and a leading-octave minus) are stripped before matching.
fn note_label_pitch_class(label: &str) -> Option<usize> {
    let note = label.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    match note {
        "C" => Some(0),
        "C#" | "Db" => Some(1),
        "D" => Some(2),
        "D#" | "Eb" => Some(3),
        "E" => Some(4),
        "F" => Some(5),
        "F#" | "Gb" => Some(6),
        "G" => Some(7),
        "G#" | "Ab" => Some(8),
        "A" => Some(9),
        "A#" | "Bb" => Some(10),
        "B" => Some(11),
        _ => None,
    }
}

/// How many spectrum bins span one semitone, for a row of `bin_count` samples
/// laid across `semitone_count` note labels (one label per semitone). The grid
/// is `(semitone_count - 1)` semitones wide and carries `bin_count` samples, so
/// the density is `(bin_count - 1) / (semitone_count - 1)`.
///
/// Derived per drawn row rather than shared frame-wide: the resonator spiral
/// changes resolution (5 vs 8 bins/semitone) when Δφ reassign toggles, and the
/// waterfall history outlives that switch — each row must be scaled by its own
/// length or its energy lands on the wrong radius. Floored at 1.0 so a degenerate
/// row can never invert the bin→semitone mapping.
fn bins_per_semitone(bin_count: usize, semitone_count: usize) -> f32 {
    if semitone_count > 1 {
        (bin_count.max(1).saturating_sub(1) as f32 / (semitone_count - 1) as f32).max(1.0)
    } else {
        1.0
    }
}

/// Position on the spiral for a fractional semitone offset. `semitone_position`
/// is in semitones from the innermost label; `pitch_class_offset` rotates the
/// whole spiral so the first label lands on its true pitch-class angle.
fn spiral_point_fractional(
    center: egui::Pos2,
    inner_radius: f32,
    radius_step: f32,
    semitone_position: f32,
    pitch_class_offset: f32,
) -> egui::Pos2 {
    let angle = -std::f32::consts::FRAC_PI_2
        + (semitone_position + pitch_class_offset) * std::f32::consts::TAU / 12.0;
    let radius = inner_radius + semitone_position * radius_step;
    center + vec2(angle.cos(), angle.sin()) * radius
}

pub(crate) fn pitch_class_color(pitch_class: usize) -> Color32 {
    match pitch_class % 12 {
        0 => Color32::from_rgb(92, 230, 105),
        1 => Color32::from_rgb(104, 222, 170),
        2 => Color32::from_rgb(112, 204, 238),
        3 => Color32::from_rgb(122, 173, 255),
        4 => Color32::from_rgb(127, 138, 255),
        5 => Color32::from_rgb(164, 116, 246),
        6 => Color32::from_rgb(212, 98, 219),
        7 => Color32::from_rgb(236, 93, 168),
        8 => Color32::from_rgb(232, 110, 121),
        9 => Color32::from_rgb(239, 167, 102),
        10 => Color32::from_rgb(230, 203, 94),
        _ => Color32::from_rgb(156, 218, 115),
    }
}

fn spiral_note_color(pitch_class: usize, intensity: f32, alpha: u8) -> Color32 {
    let base = pitch_class_color(pitch_class);
    let glow = (40.0 + intensity * 120.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        base.r().saturating_add(glow / 4),
        base.g().saturating_add(glow / 4),
        base.b().saturating_add(glow / 5),
        alpha,
    )
}

/// Adaptive thresholding so the spiral lights up local peaks rather than a wash
/// of noise. `note_gamma`/`note_spread` drive the emphasis curve and how sharply
/// neighbouring bins are suppressed.
fn spiral_contrast_strengths(values: &[f32], settings: &AnalysisSettings) -> Vec<f32> {
    if values.is_empty() {
        return Vec::new();
    }

    let peak = values.iter().copied().fold(0.0, f32::max);
    if peak <= 0.0 {
        return vec![0.0; values.len()];
    }

    let mean = values.iter().copied().sum::<f32>() / values.len() as f32;
    let gamma_norm = normalize_setting(settings.note_gamma, 0.35, 1.2);
    let spread_norm = normalize_setting(settings.note_spread, 0.15, 0.8);
    let threshold_floor = lerp(0.025, 0.11, gamma_norm);
    let threshold_ceiling = lerp(0.22, 0.36, gamma_norm);
    let threshold =
        (mean * lerp(1.15, 1.95, spread_norm) + threshold_floor).clamp(threshold_floor, threshold_ceiling);
    let scale = (1.0 - threshold).max(0.001);
    let mut strengths = vec![0.0; values.len()];

    for index in 0..values.len() {
        let intensity = values[index].clamp(0.0, 1.0);
        let normalized = ((intensity - threshold) / scale).clamp(0.0, 1.0);
        if normalized <= 0.0 {
            continue;
        }

        let left = values[index.saturating_sub(1)].clamp(0.0, 1.0);
        let right = values[(index + 1).min(values.len() - 1)].clamp(0.0, 1.0);
        let neighbor = left.max(right);
        let is_local_peak = intensity >= left && intensity >= right;
        let neighbor_guard = lerp(0.96, 0.84, spread_norm);
        let ridge = ((intensity - neighbor * neighbor_guard) / scale).clamp(0.0, 1.0);
        let focus = if is_local_peak {
            lerp(0.48, 0.78, 1.0 - spread_norm) + ridge * lerp(0.28, 0.62, 1.0 - spread_norm)
        } else {
            ridge * lerp(0.04, 0.18, spread_norm)
        };
        let emphasis = lerp(1.55, 2.65, gamma_norm);
        let emphasized = normalized.powf(emphasis) * focus;

        if emphasized > lerp(0.012, 0.05, gamma_norm) {
            strengths[index] = emphasized;
        }
    }

    strengths
}

fn normalize_setting(value: f32, min: f32, max: f32) -> f32 {
    ((value - min) / (max - min)).clamp(0.0, 1.0)
}

fn lerp(start: f32, end: f32, t: f32) -> f32 {
    start + (end - start) * t.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::{
        bins_per_semitone,
        note_label_pitch_class,
    };

    #[test]
    fn note_label_pitch_class_reads_sharp_flat_and_natural_notes() {
        assert_eq!(note_label_pitch_class("C2"), Some(0));
        assert_eq!(note_label_pitch_class("F3"), Some(5));
        assert_eq!(note_label_pitch_class("G#4"), Some(8));
        assert_eq!(note_label_pitch_class("Bb5"), Some(10));
    }

    /// The divisor is recovered from the row's own length, so the two resolutions
    /// the resonator spiral switches between (5 and 8 bins/semitone, toggled by
    /// Δφ reassign) each report their true density across the same note labels.
    #[test]
    fn bins_per_semitone_reads_each_rows_own_resolution() {
        let semitone_count = 13; // 12 semitones between the innermost/outermost label
        assert_eq!(bins_per_semitone(12 * 5 + 1, semitone_count), 5.0);
        assert_eq!(bins_per_semitone(12 * 8 + 1, semitone_count), 8.0);
    }

    /// The crux of the toggle bug: a stale history row captured at one resolution
    /// must land on the same semitone (hence the same radius) as a fresh row at
    /// another resolution — because each is scaled by its own length, not a shared
    /// frame-wide divisor. The last bin of every full row is the top semitone.
    #[test]
    fn rows_of_different_resolution_map_to_the_same_semitone() {
        let semitone_count = 13;
        let span = (semitone_count - 1) as f32;

        let coarse_len = 12 * 5 + 1; // reassign off
        let fine_len = 12 * 8 + 1; // reassign on
        let coarse_top = (coarse_len - 1) as f32 / bins_per_semitone(coarse_len, semitone_count);
        let fine_top = (fine_len - 1) as f32 / bins_per_semitone(fine_len, semitone_count);

        assert_eq!(coarse_top, span);
        assert_eq!(fine_top, span);
    }

    /// Degenerate inputs never invert the mapping (divisor floored at 1.0).
    #[test]
    fn bins_per_semitone_is_floored_for_degenerate_rows() {
        assert_eq!(bins_per_semitone(0, 13), 1.0);
        assert_eq!(bins_per_semitone(1, 13), 1.0);
        assert_eq!(bins_per_semitone(99, 1), 1.0);
    }
}
