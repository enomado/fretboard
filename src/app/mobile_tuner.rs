use eframe::egui::{
    self,
    Color32,
    FontId,
    Label,
    Rect,
    RichText,
    Sense,
    Stroke,
    StrokeKind,
    TextStyle,
    TextWrapMode,
    Ui,
    WidgetText,
    pos2,
    vec2,
};

use super::App;
use crate::audio::types::TunerPitch;
use crate::ui::segmented::SegmentedButton;
use crate::ui::tokens::{
    color,
    radius,
};

const IN_TUNE_CENTS: f32 = 3.0;
const METER_LIMIT_CENTS: f32 = 50.0;
const IN_TUNE: Color32 = Color32::from_rgb(144, 216, 183);
const OFF_PITCH: Color32 = Color32::from_rgb(237, 186, 127);

impl App {
    pub(super) fn draw_mobile_tuner(&mut self, ui: &mut Ui) {
        let pane = ui.available_rect_before_wrap();
        let size = vec2(pane.width().min(450.0), pane.height().min(360.0));
        let card = Rect::from_center_size(pane.center(), size);
        ui.allocate_rect(pane, Sense::hover());
        ui.painter().rect(
            card,
            radius::PANEL,
            color::PANEL_FILL,
            Stroke::new(1.0, color::CARD_STROKE),
            StrokeKind::Inside,
        );

        #[cfg(target_os = "android")]
        if !self.microphone_granted {
            if draw_recovery(
                ui,
                card,
                "Microphone access",
                "In Permissions, allow Microphone.",
                "Open Settings",
            ) {
                crate::android_perm::open_app_settings();
            }
            return;
        }

        match self.audio.tuner_pitch() {
            Ok(pitch) => draw_reading(ui, card, pitch.as_ref()),
            Err(_) => {
                if draw_recovery(
                    ui,
                    card,
                    "Microphone unavailable",
                    "Check microphone access, then try again.",
                    "Retry microphone",
                ) {
                    self.audio.reopen_input();
                }
            }
        }
    }
}

fn draw_reading(ui: &mut Ui, card: Rect, pitch: Option<&TunerPitch>) {
    let y = |fraction| card.top() + card.height() * fraction;
    let cents = pitch.map(|pitch| pitch.cents);
    let ink = match cents {
        Some(cents) if cents.abs() <= IN_TUNE_CENTS => IN_TUNE,
        Some(_) => OFF_PITCH,
        None => color::TEXT_HINT,
    };

    if let Some(pitch) = pitch {
        let note_size = (card.height() * 0.32).min(card.width() * 0.34).min(100.0);
        put_label(
            ui,
            card,
            y(0.30),
            RichText::new(&pitch.note_name)
                .monospace()
                .size(note_size)
                .color(color::TEXT_HEADING),
        );
        put_label(
            ui,
            card,
            y(0.50),
            RichText::new(format!("{:.1} Hz", pitch.frequency_hz.0))
                .monospace()
                .size(23.0)
                .color(color::TEXT_VALUE),
        );
        let direction = if pitch.cents.abs() <= IN_TUNE_CENTS {
            "In tune"
        } else if pitch.cents < 0.0 {
            "Flat"
        } else {
            "Sharp"
        };
        let sign = if pitch.cents.abs() < 0.05 {
            ""
        } else if pitch.cents < 0.0 {
            "−"
        } else {
            "+"
        };
        put_label(
            ui,
            card,
            y(0.88),
            RichText::new(format!("{direction}  ·  {sign}{:.1} cents", pitch.cents.abs()))
                .size(19.0)
                .color(ink),
        );
    } else {
        put_label(
            ui,
            card,
            y(0.35),
            RichText::new("Waiting for signal")
                .size(27.0)
                .color(color::TEXT_HEADING),
        );
        put_label(
            ui,
            card,
            y(0.49),
            RichText::new("Play a single sustained note.")
                .size(16.0)
                .color(color::TEXT_HINT),
        );
    }

    draw_meter(ui, card.shrink2(vec2(28.0, 0.0)), y(0.72), cents, ink);
}

fn put_label(ui: &mut Ui, card: Rect, y: f32, text: RichText) {
    // Give the label its own center so the note, readouts and actions keep their
    // alignment as the measured pitch and its accidental change.
    let galley = WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Wrap),
        card.width() - 24.0,
        TextStyle::Body,
    );
    let slot = Rect::from_center_size(pos2(card.center().x, y), galley.size());
    ui.put(slot, Label::new(galley).selectable(false));
}

fn draw_meter(ui: &Ui, rect: Rect, y: f32, cents: Option<f32>, ink: Color32) {
    let x = |cents: f32| egui::remap_clamp(cents, -METER_LIMIT_CENTS..=METER_LIMIT_CENTS, rect.x_range());
    let painter = ui.painter();
    painter.line_segment(
        [pos2(rect.left(), y), pos2(rect.right(), y)],
        Stroke::new(2.0, color::IDLE_STROKE),
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(x(-IN_TUNE_CENTS), y - 19.0), pos2(x(IN_TUNE_CENTS), y + 4.0)),
        4.0,
        IN_TUNE.gamma_multiply(0.16),
    );
    for tick in -10i32..=10 {
        let x = x(tick as f32 * 5.0);
        let height = if tick % 5 == 0 { 13.0 } else { 6.0 };
        let stroke = if tick == 0 { IN_TUNE } else { color::TEXT_MUTED };
        painter.line_segment([pos2(x, y - height), pos2(x, y)], Stroke::new(1.0, stroke));
    }
    for (cents, label) in [(-50.0, "−50"), (0.0, "0"), (50.0, "+50")] {
        painter.text(
            pos2(x(cents), y + 7.0),
            egui::Align2::CENTER_TOP,
            label,
            FontId::monospace(14.0),
            color::TEXT_HINT,
        );
    }
    if let Some(cents) = cents {
        let x = x(cents);
        painter.line_segment([pos2(x, y - 26.0), pos2(x, y)], Stroke::new(2.5, ink));
        painter.circle_filled(pos2(x, y - 26.0), 4.0, ink);
    }
}

fn draw_recovery(ui: &mut Ui, card: Rect, heading: &str, hint: &str, action: &str) -> bool {
    let center = card.center();
    put_label(
        ui,
        card,
        center.y - 46.0,
        RichText::new(heading).size(24.0).color(color::TEXT_HEADING),
    );
    put_label(
        ui,
        card,
        center.y - 10.0,
        RichText::new(hint).size(15.0).color(color::TEXT_HINT),
    );
    ui.put(
        Rect::from_center_size(center + vec2(0.0, 42.0), vec2(176.0, 48.0)),
        SegmentedButton::new(action, true).height(48.0).min_width(176.0),
    )
    .clicked()
}
