//! Pitch-roll (horizontal "waterfall table") rendering.
//!
//! A piano-roll style view: the vertical axis is **pitch**, one row per semitone
//! labelled with its note name (the "table"), and time flows **right → left** with
//! the newest sample pinned at the right edge. Two layers sit on that grid:
//!
//!   1. a **spectral heat** field — the resonator bank's per-column energy painted
//!      at each bin's own pitch. It makes *no* single-pitch decision, so there is
//!      no octave error to make: a strong overtone simply shows as a fainter cell
//!      an octave up (physically true), the fundamental as the bright low cell.
//!      Fast (per bank column) → trills and vibrato appear at full resolution.
//!   2. a **melody line** — the fused pYIN pitch, octave-stable and smoothed,
//!      coloured by intonation. It reads the melody as one clean curve on top.
//!
//! The heat is the ground truth; the line is a guide. Where the line's smoothing
//! or a rare octave slip disagrees with reality, the heat underneath shows it.
//!
//! The left gutter names every row; on the desktop the **right** gutter repeats the
//! scale but colours each name by the energy at that pitch in the current heat column —
//! a live per-note meter of what is sounding right now at the playhead. A phone keeps
//! only the names, in a gutter as narrow as they are ([`Gutters`]).
//!
//! **Time is the x axis, literally.** Each column carries its own age in seconds
//! ([`RollColumn::age_s`]) and is placed by it, so the ruler across the bottom means
//! what it says and a column the engine never published leaves a gap of exactly its
//! own width. Columns used to be laid out by *index* — evenly spaced, whatever they
//! were — which quietly made the axis a count of renderer ticks.
//!
//! **Which slice of time is on screen is a parameter** ([`TimeAxis`]), not this
//! module's opinion. It used to be one constant, `VISIBLE_SECONDS`, and two panels
//! now need two different answers: the live roll's ten seconds ending at the playhead,
//! and a recorded take read whole, by scrolling and zooming into it.
//!
//! Pure renderer: it owns no state and paints from borrowed slices over a `Rect`.
//! The history and both view windows live in the panels
//! (`app::pitch_roll_panel`, `app::take_roll` — private to `app`).

use eframe::egui::epaint::Vertex;
use eframe::egui::{
    self,
    Align2,
    Color32,
    FontId,
    Mesh,
    Painter,
    Pos2,
    Rect,
    Shape,
    Stroke,
    pos2,
};

use crate::audio::types::BankRange;
use crate::core_types::note::AccidentalStyle;
use crate::core_types::pitch::{
    Midi,
    PNote,
};
use crate::ui::theme::{
    intonation_color,
    is_touch_screen,
};
use crate::ui::tokens::color;

/// One frame of continuous detected pitch: `midi` is the fractional MIDI number
/// (integer part = note, fraction = how sharp/flat), `level` the input level 0..1
/// that fades the graph so quiet playing reads faint.
#[derive(Clone, Copy)]
pub struct PitchPoint {
    pub midi:  Midi,
    pub level: f32,
}

/// One published bank frame, ready to draw: how long ago it sounded, what the melody
/// line was, and the spectral heat of that same instant.
///
/// The two layers ride one column because the heat is only useful as the *ground
/// truth the line is checked against* — a heat column from a neighbouring instant
/// would not disagree with the line honestly, it would just be misaligned. Keeping
/// them in one record is what makes that impossible rather than merely intended.
pub struct RollColumn<'a> {
    /// Seconds between this column and the playhead, ≥ 0 — the x position.
    pub age_s: f32,
    /// The melody line's pitch here, or `None` for silence *or* a rejected octave
    /// slip (the engine decides both; the renderer draws a gap for either).
    pub pitch: Option<PitchPoint>,
    /// The layer's energy per bin. **Empty** = draw nothing (a rest).
    pub heat:  &'a [f32],
    /// The grid [`Self::heat`] is painted on, or `None` to take it from the plot's bank
    /// span (the spectrum layer's case — it *is* the bank). The salience layer carries
    /// `Some`, because the detector it mirrors may live on a different grid than the bank
    /// (see [`crate::audio::types::SalienceHeat`]); mapping its bins with the bank's span
    /// would land the whole curve at the wrong pitch when the bank is narrowed.
    pub grid:  Option<HeatGrid>,
}

/// The bin→pitch mapping of one heat column: `bin b` is at MIDI `min_midi + b /
/// bins_per_semitone`. Carried per column so a layer can paint on its own grid rather
/// than borrow the plot's — the one thing that lets the salience and spectrum layers
/// disagree about resolution without one of them drawing at the wrong height.
#[derive(Clone, Copy)]
pub struct HeatGrid {
    pub min_midi:          Midi,
    pub bins_per_semitone: f32,
}

/// Which slice of time the plot shows, how its ruler counts, and whether the past
/// fades.
///
/// All four of those used to be one constant (`VISIBLE_SECONDS = 10 s`) baked into the
/// x mapping, the ruler, the cell width and the fade. That is exactly right for the
/// live roll — a fixed span ending at the playhead — and it is why a frozen take could
/// not be drawn at all: a take runs up to 35 s and is read by scrolling and zooming
/// *into* it, so the span is a variable and "now" is usually not even on screen.
#[derive(Clone, Copy)]
pub struct TimeAxis {
    /// Age (seconds before the playhead) at the plot's **right** edge. `0.0` for the
    /// live roll, whose right edge *is* the playhead. May be negative on a frozen take
    /// still playing: the window covers time the line has not reached yet.
    pub near_s:     f32,
    /// Age (seconds) at the plot's **left** edge. `far_s - near_s` is the visible span,
    /// and therefore what one pixel is worth.
    pub far_s:      f32,
    /// The age the ruler calls zero. A column is labelled `zero_age_s - age_s`, which is
    /// one formula for both rolls because both are asking "how far is this column from
    /// the point I count from":
    ///
    /// - live: `0.0` — the zero is the playhead, so columns read `-2s`, i.e. two
    ///   seconds ago;
    /// - frozen: the age of the take's *start*, so columns read `3.5s`, i.e. three and
    ///   a half seconds **into the take** — which is how a player says where the slip
    ///   was, and is stable while the take plays and the playhead moves.
    pub zero_age_s: f32,
    /// See [`RollMode`].
    pub mode:       RollMode,
}

impl TimeAxis {
    /// The visible span in seconds, never zero — a pixel must always be worth
    /// something, however far the user zooms in.
    fn span_s(self) -> f32 {
        (self.far_s - self.near_s).max(1e-3)
    }
}

/// Whether the picture has a **now** in it.
///
/// Two things follow from that one question, and they look unrelated only until it is
/// asked: whether the heat fades into the past, and whether an empty plot invites you
/// to play a note. Both are about a live instrument being on the other end.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RollMode {
    /// The live waterfall: the right edge is the playhead, and the heat fades toward
    /// the far edge — the comet tail that makes the newest frame findable without
    /// looking for it. An empty plot is an invitation: play something.
    Live,
    /// A frozen take, read by scrolling and zooming. Every column is painted at full
    /// strength: a take has no playhead to be near, so a fade could only mean "further
    /// left", and the same audio would then change brightness as it was scrolled —
    /// the one thing evidence must not do. An empty stretch is not an invitation
    /// either; it is a rest, and that is an answer.
    Frozen,
}

/// Width of the left gutter that carries the note-name labels, in pixels.
const LABEL_W: f32 = 46.0;
/// Width of the right gutter, a second note scale coloured by the *current* heat
/// energy at each pitch — a live "which notes are sounding now" readout at the
/// playhead edge.
const RIGHT_LABEL_W: f32 = 44.0;
/// The left gutter of [`Gutters::Names`]: the widest note name at the size its row gives
/// it, plus [`NAME_PAD`]. Names in octaves 0–9 are at most ~23 px; the auto framing's pad
/// can reach the octave below the bank, whose "D#-1" is ~26.5 — and a gutter two pixels
/// narrower is not worth a clipped name. Pinned by
/// `tests::the_compact_gutter_fits_every_name`.
const COMPACT_LABEL_W: f32 = 30.0;
/// Gap between a row's name and the plot's left edge.
const NAME_PAD: f32 = 3.0;
/// The narrowest plot a roll is ever laid out with — see [`Gutters::roll_width`]. A
/// floor for "has a time axis at all", not a comfortable size: a few seconds still read
/// as columns, and a drag still has pixels to move through.
const MIN_PLOT_W: f32 = 64.0;

/// What a roll's rect spends on label gutters beside the plot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gutters {
    /// Note names left, the live heat meter right — the desktop, where width is cheap.
    NamesAndMeter,
    /// Only the note names, in a gutter no wider than they are — the phone (Stas,
    /// 2026-10-22: «более экономно… правый убрать, на левом минимум + названия нот»).
    /// The two gutters took 90 dp of a 314 dp roll on a 360 dp screen; the meter is a
    /// second copy of the scale, and the heat at the right edge already shows what is
    /// sounding now.
    Names,
    /// A compact note gutter and a separate time ruler under the mobile live plot.
    LiveMobile,
}

impl Gutters {
    /// The gutters for this screen: [`Self::Names`] on a touch screen.
    pub fn for_screen(ctx: &egui::Context) -> Self {
        if is_touch_screen(ctx) {
            Self::Names
        } else {
            Self::NamesAndMeter
        }
    }

    fn left_w(self) -> f32 {
        match self {
            Self::NamesAndMeter => LABEL_W,
            Self::Names => COMPACT_LABEL_W,
            Self::LiveMobile => 34.0,
        }
    }

    fn right_w(self) -> f32 {
        match self {
            Self::NamesAndMeter => RIGHT_LABEL_W,
            Self::Names | Self::LiveMobile => 0.0,
        }
    }

    fn time_ruler_h(self) -> f32 {
        match self {
            Self::LiveMobile => 22.0,
            Self::NamesAndMeter | Self::Names => 0.0,
        }
    }

    /// How wide a roll is given `available` width in its `ui`: all of it, but never so
    /// little that the plot between the gutters is narrower than `MIN_PLOT_W` (64 px).
    ///
    /// Without the floor a pane dragged narrower than the gutters (egui_tiles shrinks a
    /// pane to 32 px) handed [`plot_rect`] an inverted rect, and every `… / plot.width()`
    /// in the panels' gestures divided by zero or flipped sign — a drag at exactly zero
    /// width turned the take roll's time window into NaN for good. The overflow is the
    /// pane's `ScrollArea` to scroll, as for any other wide content.
    pub fn roll_width(self, available: f32) -> f32 {
        available.max(self.left_w() + self.right_w() + MIN_PLOT_W)
    }

    /// Where a row's name ends — right-aligned against the plot, [`NAME_PAD`] off it on
    /// the phone; the desktop keeps the 6 px it always had.
    fn name_right(self) -> f32 {
        match self {
            Self::NamesAndMeter => LABEL_W - 6.0,
            Self::Names | Self::LiveMobile => self.left_w() - NAME_PAD,
        }
    }
}

/// The octave-anchor C label. Brighter than the [`color::TEXT_MUTED`] rows around
/// it because it is the one row you navigate by — at a zoomed-out view it is the
/// *only* row still labelled (see [`LABEL_MIN_ROW_H`]).
const LABEL_OCTAVE: Color32 = Color32::from_rgb(196, 202, 211);
/// The "now" edge. File-local rather than a token: only this panel has a
/// playhead, and `ui::tokens` is the vocabulary for chrome shared across modules.
const PLAYHEAD: Color32 = Color32::from_rgb(70, 76, 86);
/// Shading over the accidental rows, so the grid reads like a piano's black keys.
/// A translucent black rather than a colour: it must darken whatever heat is
/// already painted under it, not replace it.
const ACCIDENTAL_ROW_SHADE: Color32 = Color32::from_black_alpha(46);
/// The time ruler's lines and labels. File-local, like [`PLAYHEAD`], and for the same
/// reason: only this panel has a time axis, and `ui::tokens` is the vocabulary for
/// chrome that is spoken in more than one module. Deliberately dim — the ruler is for
/// reading the melody against, not for looking at.
const TIME_GRID_LINE: Color32 = Color32::from_rgb(46, 51, 59);
const TIME_GRID_LABEL: Color32 = Color32::from_rgb(84, 90, 100);

/// Where the plot itself sits inside `rect` — between the two label gutters (names
/// left, live heat scale right).
///
/// Public because a panel that lets the user *scroll* the axis has to turn a pointer
/// position into a time, and that means knowing where the axis starts. Deriving it
/// there from `LABEL_W` would be a second opinion about the layout, and the day the
/// gutter changed width the two would disagree by exactly that much.
pub fn plot_rect(rect: Rect, gutters: Gutters) -> Rect {
    Rect::from_min_max(
        pos2(rect.left() + gutters.left_w(), rect.top()),
        pos2(
            rect.right() - gutters.right_w(),
            rect.bottom() - gutters.time_ruler_h(),
        ),
    )
}

/// Where a (time, pitch) lands in the plot — **the** answer, not an answer.
///
/// Every layer here places things by these two formulas, and so does anything a panel
/// paints *on top* of the roll: `app::take_roll` draws the player's note marks against
/// the same grid as the heat they are marking. A mark drawn by a second copy of this
/// arithmetic would sit a few pixels off the evidence it points at — and would drift
/// further the day either formula changed, silently, because both pictures would still
/// look plausible.
///
/// This module has already paid for that lesson once: the time span used to be a
/// constant baked into four separate places, which is why a scrollable roll could not
/// exist at all until they were unified into [`TimeAxis`].
#[derive(Clone, Copy)]
pub struct RollMapping {
    plot:          Rect,
    gutters:       Gutters,
    view_lo:       f32,
    /// Visible pitch span in semitones, never zero — a pixel is always worth something.
    span:          f32,
    time:          TimeAxis,
    px_per_second: f32,
}

impl RollMapping {
    /// `view_lo`/`view_hi` are the fractional MIDI numbers at the plot's bottom/top.
    pub fn new(rect: Rect, gutters: Gutters, view_lo: f32, view_hi: f32, time: TimeAxis) -> Self {
        let plot = plot_rect(rect, gutters);
        let span = (view_hi - view_lo).max(1.0);
        Self {
            plot,
            gutters,
            view_lo,
            span,
            time,
            px_per_second: plot.width() / time.span_s(),
        }
    }

    /// The plot's rect — what the axes are measured against.
    pub fn plot(self) -> Rect {
        self.plot
    }

    /// Pitch → y: higher pitch is higher on screen (smaller y).
    pub fn y_of(self, midi_f: f32) -> f32 {
        self.plot.bottom() - (midi_f - self.view_lo) / self.span * self.plot.height()
    }

    /// Age → x: the right edge is the newest instant on screen (`near_s` — the playhead
    /// itself on the live roll), the past runs left at a fixed number of pixels per
    /// second. This is the whole axis fix — a column lands where its *time* says, not
    /// where its position in the buffer says.
    pub fn x_of(self, age_s: f32) -> f32 {
        self.plot.right() - (age_s - self.time.near_s) * self.px_per_second
    }

    /// Pixels per semitone — a row's height.
    fn px_per_semitone(self) -> f32 {
        self.plot.height() / self.span
    }
}

/// Paint the pitch roll into `rect`.
///
/// `columns` are the published bank frames oldest → newest, each carrying its own
/// age, the line's pitch and the heat of that instant. `bank` is the bank's pitch
/// range, which maps each heat bin to a pitch. `view_lo`/
/// `view_hi` are the fractional MIDI numbers at the bottom/top edges of the plot, so a
/// rising melody scrolls the rows smoothly. `time` is the slice of time on screen —
/// see [`TimeAxis`].
///
/// Columns outside `time` are the caller's to leave out: it knows the cadence, so it
/// can keep the one column either side that the line needs to enter and leave the
/// edges, which this function could only guess at.
/// `show_line` paints the melody line — the detector's **decision**. It is a parameter
/// because the two panels want opposite defaults, and for a reason that is not taste:
/// the live roll is a mirror to play into and the line is the whole point of it, while
/// a take being *marked up* must not show the marker the answer they are supposed to be
/// providing (`app::take_marks`). The heat underneath is unaffected either way — it
/// decides nothing, so it can be looked at without being agreed with.
///
/// `gutters` decides what `rect` spends beside the plot — see [`Gutters`]; the right-hand
/// meter is drawn only where there is a gutter for it.
#[expect(
    clippy::too_many_arguments,
    reason = "independent per-frame inputs of one paint call; the coupled ones already travel as RollMapping/TimeAxis"
)]
pub fn draw_pitch_roll(
    painter: &Painter,
    rect: Rect,
    gutters: Gutters,
    columns: &[RollColumn<'_>],
    bank: BankRange,
    view_lo: f32,
    view_hi: f32,
    time: TimeAxis,
    style: AccidentalStyle,
    show_line: bool,
) {
    let map = RollMapping::new(rect, gutters, view_lo, view_hi, time);
    let plot = map.plot();

    painter.rect_filled(plot, 0.0, color::HEAT_BG);

    // Layer order: grid rows + ruler lines (bottom) → spectral heat → melody line →
    // playhead and ruler labels (top). The lines go under the evidence because they are
    // only something to read it against; the labels and the playhead go over it, because
    // they are read *themselves* and the heat would otherwise paint them out — a ruler
    // whose numbers vanish exactly where something sounded is a ruler for the rests.
    //
    // The data layers are clipped to the plot. Columns may legitimately lie past its
    // edges — the take roll keeps a cull margin so the line can enter and leave the
    // window (`app::take_roll::CULL_MARGIN_S`) — and unclipped, a zoomed-in take painted
    // that margin over the note names in both gutters: at a one-second window a tenth of a
    // second is wider than either gutter.
    let data = painter.with_clip_rect(plot);
    draw_rows(painter, rect, map, view_lo, view_hi, style);
    draw_time_grid_lines(painter, map);
    draw_heat(&data, map, columns, bank);
    if show_line {
        draw_graph(&data, map, columns);
    }
    draw_playhead(painter, map);
    draw_time_grid_labels(painter, map);
    if gutters == Gutters::NamesAndMeter {
        draw_right_scale(painter, map, view_lo, view_hi, style, columns, bank);
    }
}

/// Roughly how many gridlines the ruler aims for across the plot. The step is then
/// rounded *up* to a readable one, so this is a ceiling on the density, not a promise.
const TIME_GRID_TARGET_LINES: f32 = 5.0;

/// The ruler's step in seconds for a visible span: 1, 2 or 5 times a power of ten.
///
/// A fixed step cannot survive a zoom — 2 s draws nothing across a 0.4 s window and a
/// picket fence across 35 s. Rounding to 1-2-5 is what keeps the labels readable
/// (0.5, 1.0, 1.5 — never 0.43, 0.86): people read time in those steps, and a ruler is
/// only useful if a glance converts it to a number.
///
/// The live roll's 10 s span comes out at exactly 2 s — the constant this replaced —
/// so making the axis a variable did not move the ruler it already had.
fn tick_step_s(span_s: f32) -> f32 {
    let target = span_s / TIME_GRID_TARGET_LINES;
    // Split the target into a power of ten and a 1..10 mantissa, then snap the
    // mantissa to the nearest readable one. The bounds are the midpoints on a log
    // scale, so a span drifts to the nearer step rather than the smaller one.
    let magnitude = 10f32.powf(target.log10().floor());
    let mantissa = target / magnitude;
    let snapped = if mantissa < 1.5 {
        1.0
    } else if mantissa < 3.5 {
        2.0
    } else if mantissa < 7.5 {
        5.0
    } else {
        10.0
    };
    magnitude * snapped
}

/// The time ruler's ticks: `(x, ruler value in seconds)` every [`tick_step_s`] seconds,
/// plus how many decimals the labels need.
///
/// The ruler is what makes the axis checkable by eye rather than by argument — the thing
/// this panel spent its whole life not having. A trill's rate, a note's length and a bow
/// change all become measurable off the screen instead of inferred.
///
/// The ticks are placed on round **ruler** values rather than round ages, which is
/// what makes them stand still while a frozen take is scrolled under them: you read
/// 2.0, 2.5, 3.0, not 2.13, 2.63, 3.13 sliding along with the drag.
///
/// One list for both halves of the ruler — the lines painted under the heat and the
/// labels painted over it ([`draw_pitch_roll`]) — so a label cannot stand beside a line
/// computed a second time.
fn time_ticks(map: RollMapping) -> (Vec<(f32, f32)>, usize) {
    let (plot, time) = (map.plot(), map.time);
    let step = tick_step_s(time.span_s());
    // Ruler value ↔ age is `label = zero_age_s - age`, so walk the labels the window
    // spans and convert each back to the age that places it. The left edge is the older
    // one, hence the lower label.
    let label_lo = time.zero_age_s - time.far_s;
    let label_hi = time.zero_age_s - time.near_s;
    // Decimals from the step: a 0.5 s ruler reading "2s, 2s, 3s" is worse than none.
    let decimals = if step >= 1.0 {
        0
    } else if step >= 0.1 {
        1
    } else {
        2
    };

    let mut ticks = Vec::new();
    let mut tick = (label_lo / step).ceil();
    while tick * step <= label_hi {
        let label = tick * step;
        let x = map.x_of(time.zero_age_s - label);
        tick += 1.0;
        // A line on the right edge has no room for its label — it would be painted over
        // the note scale in the gutter. On the live roll that edge is also the playhead,
        // which is already marked and whose "-0s" would say nothing anyway.
        if x < plot.left() || x > plot.right() - 1.0 {
            continue;
        }
        ticks.push((x, label));
    }
    (ticks, decimals)
}

/// The ruler's vertical lines — under the heat, see [`draw_pitch_roll`].
fn draw_time_grid_lines(painter: &Painter, map: RollMapping) {
    let plot = map.plot();
    for (x, _) in time_ticks(map).0 {
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, TIME_GRID_LINE),
        );
    }
}

/// The ruler's numbers — over the heat, see [`draw_pitch_roll`].
fn draw_time_grid_labels(painter: &Painter, map: RollMapping) {
    let plot = map.plot();
    let separate_ruler = map.gutters == Gutters::LiveMobile;
    let (y, size, ink) = if separate_ruler {
        (plot.bottom() + 5.0, 12.0, color::TEXT_HINT)
    } else {
        (plot.bottom() - 3.0, 9.0, TIME_GRID_LABEL)
    };
    let (ticks, decimals) = time_ticks(map);
    for (x, label) in ticks {
        let (x, align) = if !separate_ruler {
            (x + 3.0, Align2::LEFT_BOTTOM)
        } else if x - plot.left() < 1.0 {
            (x + 2.0, Align2::LEFT_TOP)
        } else {
            (x, Align2::CENTER_TOP)
        };
        painter.text(
            pos2(x, y),
            align,
            format!("{label:.decimals$}s"),
            FontId::proportional(size),
            ink,
        );
    }
    if separate_ruler {
        painter.text(
            pos2(plot.right(), y),
            Align2::RIGHT_TOP,
            "Now",
            FontId::proportional(size),
            color::TEXT_HEADING,
        );
    }
}

/// Playhead: a faint vertical marker at the newest instant — age zero, wherever the axis
/// puts it. On the live roll that is always the right edge (`near_s == 0`); on a take
/// still playing it walks across the window as the take fills in, and parks where the
/// take's frames end. Scrolled off, it is simply not drawn: a marker clamped to the edge
/// would claim the take ends there.
///
/// Its own layer, not part of the melody line's. It used to be drawn at the end of the
/// line, so it vanished whenever the line did — with the line switched off, which is how
/// a take is *marked* (`app::take_marks`), and on a stretch with no pitch at all. Both are
/// exactly when the user needs to see where the take has got to: the playhead says
/// *when*, and says nothing about what the detector decided.
fn draw_playhead(painter: &Painter, map: RollMapping) {
    let plot = map.plot();
    let head_x = map.x_of(0.0);
    if head_x >= plot.left() && head_x <= plot.right() {
        painter.line_segment(
            [pos2(head_x - 0.5, plot.top()), pos2(head_x - 0.5, plot.bottom())],
            Stroke::new(1.0, PLAYHEAD),
        );
    }
}

/// The right-hand note scale: the same rows as the left gutter, but each label is
/// coloured by the energy at that pitch in the **current** (newest) heat column —
/// dim when nothing sounds there, bright cyan when it does. Sitting at the playhead
/// edge, it reads as a live per-note level meter of what is playing right now.
fn draw_right_scale(
    painter: &Painter,
    map: RollMapping,
    view_lo: f32,
    view_hi: f32,
    style: AccidentalStyle,
    columns: &[RollColumn<'_>],
    bank: BankRange,
) {
    let plot = map.plot();
    // "Now" = the newest *non-empty* column at or left of the right edge, so a
    // one-frame dropout doesn't blink the whole scale dark.
    //
    // At or left of the edge, because the caller may hand in columns past it: the take
    // roll keeps a cull margin beyond the window so its line can leave the edge
    // (`app::take_roll::CULL_MARGIN_S`). The meter sits at the edge and reads as "what
    // sounds here"; a column a tenth of a second off screen would light notes the user
    // cannot see anywhere in the plot. On the live roll the edge is the playhead and
    // every column qualifies.
    let current = columns
        .iter()
        .rev()
        .filter(|c| c.age_s >= map.time.near_s)
        .find_map(|c| heat_grid(c, bank).map(|grid| (c.heat, grid)));

    let row_h = map.px_per_semitone();
    let lo = view_lo.floor() as i32;
    let hi = view_hi.ceil() as i32;
    let x = plot.right() + 6.0;

    for midi in lo..=hi {
        // The padded view can run past MIDI 0..=127; a row out there is not a note
        // and has no name to show.
        let Ok(note) = PNote::try_from(midi) else {
            continue;
        };
        let pc = midi.rem_euclid(12);
        // Mirror the left gutter's density: every row when tall enough, else only C.
        if row_h < LABEL_MIN_ROW_H && pc != 0 {
            continue;
        }
        let energy = current.map_or(0.0, |(heat, grid)| note_energy(heat, grid, midi));
        let size = if pc == 0 {
            (row_h * 0.72).clamp(9.0, 13.0)
        } else {
            (row_h * 0.68).clamp(8.0, 12.0)
        };
        painter.text(
            pos2(x, map.y_of(midi as f32)),
            Align2::LEFT_CENTER,
            style.midi_name(note),
            FontId::proportional(size),
            label_heat_color(energy),
        );
    }
}

/// Right-scale label colour: muted grey-blue with no energy → bright cyan when the
/// note is sounding. `powf(0.6)` lifts quiet energy so a soft note still shows.
fn label_heat_color(energy: f32) -> Color32 {
    let t = energy.clamp(0.0, 1.0).powf(0.6);
    let r = (100.0 + 22.0 * t).round() as u8;
    let g = (106.0 + 100.0 * t).round() as u8;
    let b = (116.0 + 124.0 * t).round() as u8;
    Color32::from_rgb(r, g, b)
}

/// The grid a column's heat is painted on: its own when it carries one (the salience
/// layer), else the bank's span over the column's own length (the spectrum layer, which
/// *is* the bank — see [`RollColumn::grid`]). `None` for a column too short to map: an
/// empty one is a rest, and one bin has no span to divide.
///
/// The one place that answer is given, for both readers of a column — the heat field and
/// the right-hand meter. The meter used to derive the bank's grid on its own and ignore
/// the column's, so on the salience layer it lit notes the field beside it painted
/// somewhere else.
fn heat_grid(column: &RollColumn<'_>, bank: BankRange) -> Option<HeatGrid> {
    if column.heat.len() < 2 {
        return None;
    }
    Some(column.grid.unwrap_or(HeatGrid {
        min_midi:          Midi::from(bank.lo()),
        // The bank is never empty (`lo < hi`), so only the column could fail to map —
        // and that was ruled out above.
        bins_per_semitone: (column.heat.len() - 1) as f32 / bank.span_f32(),
    }))
}

/// Peak energy within ±½ semitone of note `midi` in one heat column, or 0 for a note the
/// column's grid does not reach — no bins there means nothing was measured, not that the
/// nearest edge bin's energy belongs to it.
fn note_energy(heat: &[f32], grid: HeatGrid, midi: i32) -> f32 {
    let center = (midi as f32 - grid.min_midi.0) * grid.bins_per_semitone;
    let half = grid.bins_per_semitone * 0.5;
    let last = (heat.len() - 1) as f32;
    if center + half < 0.0 || center - half > last {
        return 0.0;
    }
    let b0 = (center - half).clamp(0.0, last) as usize;
    let b1 = (center + half).clamp(0.0, last) as usize;
    heat[b0..=b1].iter().copied().fold(0.0, f32::max)
}

/// The pitch grid: one horizontal band per semitone. Accidental ("black-key")
/// rows are shaded darker so the octave shape reads at a glance (like a piano
/// roll), C-boundaries are drawn a touch brighter, and every row wide enough to
/// fit a label (plus every C regardless) is named in the left gutter.
fn draw_rows(
    painter: &Painter,
    rect: Rect,
    map: RollMapping,
    view_lo: f32,
    view_hi: f32,
    style: AccidentalStyle,
) {
    let plot = map.plot();
    // Semitones per pixel is `span / height`; invert for pixels per semitone, which
    // decides whether a per-row label fits.
    let row_h = map.px_per_semitone();
    let lo = view_lo.floor() as i32;
    let hi = view_hi.ceil() as i32;

    let mobile = map.gutters == Gutters::LiveMobile;
    let grid = painter.with_clip_rect(plot);
    for midi in lo..=hi {
        let center_y = map.y_of(midi as f32);
        let top_y = map.y_of(midi as f32 + 0.5);
        let bottom_y = map.y_of(midi as f32 - 0.5);
        let pc = midi.rem_euclid(12);
        // Black keys on a piano: C#, D#, F#, G#, A#.
        let is_accidental = matches!(pc, 1 | 3 | 6 | 8 | 10);

        if is_accidental {
            grid.rect_filled(
                Rect::from_min_max(pos2(plot.left(), top_y), pos2(plot.right(), bottom_y)),
                0.0,
                ACCIDENTAL_ROW_SHADE,
            );
        }

        // Row boundary line; the C boundary (octave) is brighter as a landmark.
        let line_col = if pc == 0 {
            color::GRID_LINE_STRONG
        } else {
            color::GRID_LINE
        };
        grid.line_segment(
            [pos2(plot.left(), bottom_y), pos2(plot.right(), bottom_y)],
            Stroke::new(1.0, line_col),
        );

        // Label the row when it is tall enough to read; always label C so there is
        // an octave anchor even in a zoomed-out (many-row) view. The padded view can
        // run past MIDI 0..=127: such a row keeps its shading but has no name.
        if let Ok(note) = PNote::try_from(midi)
            && (row_h >= LABEL_MIN_ROW_H || pc == 0)
        {
            let (ink, size) = if pc == 0 {
                (LABEL_OCTAVE, (row_h * 0.72).clamp(9.0, 13.0))
            } else if mobile {
                (color::TEXT_HINT, (row_h * 0.72).clamp(9.0, 13.0))
            } else {
                (color::TEXT_MUTED, (row_h * 0.68).clamp(8.0, 12.0))
            };
            let label = painter.layout_no_wrap(style.midi_name(note), FontId::proportional(size), ink);
            let pos = Align2::RIGHT_CENTER.anchor_size(
                pos2(rect.left() + map.gutters.name_right(), center_y),
                label.size(),
            );
            // A partially visible row can keep its grid, but must not show half a name
            // when the pitch window glides or a finger drags it.
            if !mobile || (pos.top() >= plot.top() && pos.bottom() <= plot.bottom()) {
                painter.galley(pos.min, label, ink);
            }
        }
    }
}

/// Row height (px) below which a note name no longer fits, so only the C rows stay
/// labelled.
///
/// This is what couples the *framing* to what the panel actually reads like: rows are
/// `plot_height / span` tall, so an over-wide view silently degrades the grid to
/// octave landmarks only. Framing that keeps the span under `plot_height / this` is
/// what keeps every note named — see `app::pitch_roll_panel::reframe`.
pub(crate) const LABEL_MIN_ROW_H: f32 = 9.0;

/// Below this normalized magnitude a heat bin is treated as noise and skipped —
/// keeps the field to a note + its partials (not a wash) and the mesh small.
const HEAT_GATE: f32 = 0.16;

/// The mean gap between the given columns, in seconds — how long one frame lasts.
///
/// Two layers need it and need to agree: it is a heat cell's width, and it is the
/// distance beyond which the line breaks rather than guessing across a hole. Measured
/// rather than assumed, because the bank's cadence is a user setting (8..80 ms) and
/// the publish jitters around it anyway.
///
/// Measured across **the columns handed in**, not from `columns[0].age_s` alone —
/// that older form quietly assumed the newest column sits at the playhead, which is
/// true only while nobody culls to a window. A frozen take scrolled to its middle has
/// no column at age 0 at all, and the assumption would have inflated the gap by the
/// scroll distance: every cell a mile wide and the line joined across real holes.
fn mean_gap_s(columns: &[RollColumn<'_>]) -> f32 {
    let (Some(oldest), Some(newest)) = (columns.first(), columns.last()) else {
        return 0.0;
    };
    match columns.len() {
        0 | 1 => 0.0,
        n => (oldest.age_s - newest.age_s) / (n - 1) as f32,
    }
}

/// The spectral heat field: each frame's resonator column painted at every bin's
/// own pitch height, at the x its own age puts it. An *empty* column is a silent
/// frame (gated out by the panel) → nothing painted, a clean gap.
///
/// All cells go into one [`Mesh`] (a single draw call) instead of thousands of
/// `rect_filled` shapes — the whole grid is visible here (unlike the staff, which
/// clips to five lines), so the cell count is high.
///
/// Bin → pitch: a column paints on its own [`RollColumn::grid`] when it has one (the
/// salience layer, whose detector may not share the bank's span). The spectrum layer
/// carries no grid and falls back to the bank: it spans `bank.lo()..=bank.hi()`,
/// and bins-per-semitone is derived from a column's length (it changes with the
/// reassignment toggle, so we read it rather than assume it), the same way the staff's
/// waterfall does. A per-column grid is what keeps a mid-history frontend switch — old
/// bank columns beside fresh RT-SWIPE ones, two grids in one draw — honest.
fn draw_heat(painter: &Painter, map: RollMapping, columns: &[RollColumn<'_>], bank: BankRange) {
    let (plot, time) = (map.plot(), map.time);
    // A cell is one *frame*, so it is as wide as the gap between frames — measured,
    // not assumed: the bank's cadence is a user setting (8..80 ms) and the publish
    // jitters around it anyway. The mean is robust enough here (a dropped frame moves
    // it by one 600th) and, crucially, keeps a cell an *instant* rather than an
    // interval: a frame the engine never published then leaves a hole exactly its own
    // width, instead of its neighbour smearing across the missing time. +0.6 closes
    // the hairline seams fractional sizes leave.
    let cell_w = mean_gap_s(columns) * map.px_per_second + 0.6;

    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    for column in columns {
        // Each column on its own grid — the spectrum's is the bank's, salience carries
        // its detector's. `cell_h` follows the grid too, so a finer grid draws thinner
        // cells rather than the coarse bank spacing stretched over them.
        let Some(grid) = heat_grid(column, bank) else {
            continue; // silent frame → gap
        };
        let cell_h = (map.px_per_semitone() / grid.bins_per_semitone + 0.6).max(1.5);
        let cx = map.x_of(column.age_s);
        // Older columns fade toward the far edge — but only where there is a "now" to
        // fade away from (see [`RollMode`]). Keyed off time, so the fade is a real
        // half-life rather than "how much of the buffer ago" — the same reading
        // regardless of cadence.
        let recency = match time.mode {
            RollMode::Live => 1.0 - ((column.age_s - time.near_s) / time.span_s()).clamp(0.0, 1.0),
            RollMode::Frozen => 1.0,
        };
        for (bin, &value) in column.heat.iter().enumerate() {
            if value < HEAT_GATE {
                continue;
            }
            let midi = grid.min_midi.0 + bin as f32 / grid.bins_per_semitone;
            let cy = map.y_of(midi);
            if cy < plot.top() || cy > plot.bottom() {
                continue; // off the visible pitch window
            }
            let color = heat_color(value, recency);
            let (x0, x1) = (cx - cell_w * 0.5, cx + cell_w * 0.5);
            let (y0, y1) = (cy - cell_h * 0.5, cy + cell_h * 0.5);
            let base = mesh.vertices.len() as u32;
            for pos in [pos2(x0, y0), pos2(x1, y0), pos2(x1, y1), pos2(x0, y1)] {
                mesh.vertices.push(Vertex { pos, uv, color });
            }
            mesh.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Heat cell colour: a cool blue ramp that brightens with magnitude, dimmed with
/// age. Cool + magnitude-scaled so the warm intonation *line* reads clearly on top.
fn heat_color(value: f32, recency: f32) -> Color32 {
    let v = value.clamp(0.0, 1.0);
    let f = (0.4 + recency * 0.6) * v;
    let r = (30.0 + 70.0 * f).round() as u8;
    let g = (54.0 + 130.0 * f).round() as u8;
    let b = (72.0 + 150.0 * f).round() as u8;
    let a = (40.0 + 200.0 * f).clamp(0.0, 245.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// The played-pitch graph: consecutive non-silent frames joined into a line that
/// flows in from the left and ends at the playhead (right edge). Each segment is
/// coloured by that frame's intonation and faded by its level; a silent frame
/// breaks the line so rests show as gaps.
fn draw_graph(painter: &Painter, map: RollMapping, columns: &[RollColumn<'_>]) {
    let (plot, time) = (map.plot(), map.time);
    if !columns.iter().any(|c| c.pitch.is_some()) {
        // Nothing to draw. On the live roll that is an invitation; on a frozen take it
        // is a rest, and a rest is an answer — printing "play a note…" over a stretch
        // of a recording the user is reading would be telling them their evidence is
        // missing when it is the evidence itself.
        if time.mode == RollMode::Live {
            painter.text(
                plot.center(),
                Align2::CENTER_CENTER,
                "play a note…",
                FontId::proportional(14.0),
                color::TEXT_MUTED,
            );
        }
        return;
    }

    // A stretch of missing frames is not a straight glide between the two frames that
    // bracket it — we simply do not know what happened in there. So the line breaks
    // over a gap much longer than the cadence, exactly as it does over silence: the
    // panel would rather show a hole than invent a segment. 3× is loose enough to
    // survive the publish jitter and tight enough to catch a real drop.
    let max_join_s = mean_gap_s(columns) * 3.0;

    let mut prev: Option<(Pos2, f32)> = None;
    for column in columns {
        let Some(point) = column.pitch else {
            prev = None; // silence (or a rejected slip) → break the line
            continue;
        };
        let x = map.x_of(column.age_s);
        let Midi(midi) = point.midi;
        let y = map.y_of(midi);
        let y = if map.gutters == Gutters::LiveMobile {
            // The plot clips old notes at their actual pitch as auto framing moves.
            // Pinning them to an edge would draw a false pitch in the history.
            y
        } else {
            y.clamp(plot.top(), plot.bottom())
        };
        let here = pos2(x, y);

        let cents = (midi - midi.round()) * 100.0;
        let base = intonation_color(cents);
        // Louder → more opaque, so dynamics read in the trail; sqrt lifts quiet notes.
        let alpha = (60.0 + point.level.clamp(0.0, 1.0).sqrt() * 195.0).clamp(0.0, 255.0) as u8;
        let color = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha);

        if let Some((from, from_age)) = prev
            && from_age - column.age_s <= max_join_s
        {
            painter.line_segment([from, here], Stroke::new(2.0, color));
        }
        painter.circle_filled(here, 1.8, color);
        prev = Some((here, column.age_s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The live roll's axis, as `app::pitch_roll_panel` builds it.
    const LIVE: TimeAxis = TimeAxis {
        near_s:     0.0,
        far_s:      10.0,
        zero_age_s: 0.0,
        mode:       RollMode::Live,
    };

    fn column(age_s: f32) -> RollColumn<'static> {
        RollColumn {
            age_s,
            pitch: None,
            heat: &[],
            grid: None,
        }
    }

    /// REGRESSION: making the span a variable must not have moved the ruler the live
    /// roll already had.
    ///
    /// It read every 2 s across its 10 s window, from a constant. That constant is gone,
    /// and if the replacement disagrees with it the live panel's picture changed as a
    /// side effect of a feature built next to it — which is exactly what a refactor is
    /// not allowed to do, and nothing else here would notice.
    #[test]
    fn the_live_ruler_still_reads_every_two_seconds() {
        assert_eq!(tick_step_s(LIVE.span_s()), 2.0);
    }

    /// The ruler stays readable at any zoom, which is the whole reason the step is
    /// computed rather than fixed: 2 s draws *nothing* across a window zoomed to a
    /// note's attack, and a picket fence across a 35 s take.
    #[test]
    fn the_ruler_step_is_readable_at_any_zoom() {
        for span_s in [0.05_f32, 0.2, 1.0, 3.0, 10.0, 35.0, 120.0] {
            let step = tick_step_s(span_s);
            let lines = span_s / step;
            assert!(
                (1.0..=12.0).contains(&lines),
                "a {span_s} s window gets {lines:.1} gridlines at a {step} s step"
            );
            // 1-2-5×10ᵏ: what makes a glance convert to a number. Normalise the step to
            // its mantissa and check it is one of the three.
            let mantissa = step / 10f32.powf(step.log10().floor());
            assert!(
                [1.0, 2.0, 5.0].iter().any(|m| (m - mantissa).abs() < 1e-3),
                "step {step} is not a 1-2-5 step (mantissa {mantissa})"
            );
        }
    }

    /// REGRESSION: the frame gap is measured across the columns handed in, **not** from
    /// the oldest one's age alone.
    ///
    /// The old form divided `columns[0].age_s` by the count, which silently assumed the
    /// newest column sits at the playhead. True while nobody culls; false the moment a
    /// frozen take is scrolled to its middle, where the newest visible column can be
    /// twenty seconds old. The gap would then be inflated by the whole scroll distance —
    /// every heat cell drawn a mile wide, and the line cheerfully joined across real
    /// holes, because `max_join_s` is three of these.
    #[test]
    fn the_frame_gap_is_measured_across_the_columns_given() {
        // Six columns, 16 ms apart, sitting 20 s in the past — a scrolled take.
        let scrolled: Vec<RollColumn<'_>> = (0..6).map(|i| column(20.08 - i as f32 * 0.016)).collect();
        let gap = mean_gap_s(&scrolled);
        assert!(
            (gap - 0.016).abs() < 1e-4,
            "gap is {gap:.4} s between frames 16 ms apart; the scroll distance leaked in"
        );

        // The live case — newest at the playhead — must be unchanged by that fix.
        let live: Vec<RollColumn<'_>> = (0..6).map(|i| column(0.08 - i as f32 * 0.016)).collect();
        assert!((mean_gap_s(&live) - 0.016).abs() < 1e-4);

        // One column has no gap to measure, and must not divide by zero to find out.
        assert_eq!(mean_gap_s(&[column(1.0)]), 0.0);
        assert_eq!(mean_gap_s(&[]), 0.0);
    }

    // ---- Rendered through the real egui/epaint/wgpu stack, like `tests/pill_layout.rs`.
    //
    // Layering and visibility are not reachable from the mapping arithmetic: a playhead
    // that is computed right and never painted, or a label painted right and then painted
    // over, both pass every test above
    // (`memory/interaction-needs-kittest-not-state-tests.md`).

    use eframe::egui::Vec2;
    use egui_kittest::Harness;
    use image::RgbaImage;

    use crate::core_types::pitch::PNote;

    /// The default bank, 12..=108 — the span the spectrum layer's bins are spread over.
    fn full_bank() -> BankRange {
        BankRange::new(PNote::new(12).unwrap(), PNote::new(108).unwrap())
    }

    const PLOT_SIZE: Vec2 = Vec2::new(700.0, 320.0);

    /// Paint the roll and return the image with the rect the layout **actually** gave it
    /// — recorded from inside the frame, because kittest's central panel insets it.
    fn render(
        columns: Vec<RollColumn<'static>>,
        gutters: Gutters,
        view: (f32, f32),
        time: TimeAxis,
        show_line: bool,
    ) -> (RgbaImage, RollMapping) {
        let mut harness = Harness::builder()
            .with_pixels_per_point(1.0)
            .with_size(PLOT_SIZE + Vec2::splat(40.0))
            .build_ui_state(
                move |ui, drawn: &mut Rect| {
                    let (rect, _) = ui.allocate_exact_size(PLOT_SIZE, egui::Sense::hover());
                    *drawn = rect;
                    draw_pitch_roll(
                        &ui.painter_at(rect),
                        rect,
                        gutters,
                        &columns,
                        full_bank(),
                        view.0,
                        view.1,
                        time,
                        AccidentalStyle::Sharps,
                        show_line,
                    );
                },
                Rect::ZERO,
            );
        harness.run_steps(2);
        let img = harness.render().expect("wgpu render failed");
        let map = RollMapping::new(*harness.state(), gutters, view.0, view.1, time);
        (img, map)
    }

    /// The phone's gutter ([`Gutters::Names`]) holds every name the roll can show — both
    /// spellings, every MIDI note, at the size a name gets on the tallest rows — with
    /// [`NAME_PAD`] to spare, and the plot starts right after it.
    ///
    /// Measured with the app's own fonts (`theme::install_fonts`), because the width is a
    /// property of the glyphs: a name wider than the gutter is painted past the roll's
    /// left edge, where `painter_at(rect)` clips its first letter.
    #[test]
    fn the_compact_gutter_fits_every_name() {
        let mut harness = Harness::builder()
            .with_context_setup(crate::ui::theme::install_fonts)
            .build_ui_state(
                |ui, widest: &mut f32| {
                    // Every MIDI note, not just the bank's: the auto framing pads past
                    // the played range (`VIEW_PAD`), and "A#-1" is a glyph wider than
                    // anything inside the default bank.
                    for midi in 0..=127 {
                        let note = PNote::new(midi).unwrap();
                        // The largest size `draw_rows` gives the name: 13 px for a C, the
                        // octave anchor, 12 px for the rest.
                        let size = if midi % 12 == 0 { 13.0 } else { 12.0 };
                        for style in [AccidentalStyle::Sharps, AccidentalStyle::Flats] {
                            let galley = ui.painter().layout_no_wrap(
                                style.midi_name(note),
                                FontId::proportional(size),
                                Color32::WHITE,
                            );
                            *widest = widest.max(galley.size().x);
                        }
                    }
                },
                0.0_f32,
            );
        harness.run_steps(1);
        let widest = *harness.state();
        let rect = Rect::from_min_size(pos2(10.0, 0.0), Vec2::new(300.0, 200.0));
        let plot = plot_rect(rect, Gutters::Names);
        assert!(
            widest <= Gutters::Names.name_right(),
            "the widest name is {widest:.1} px; the phone's gutter leaves {:.1}",
            Gutters::Names.name_right()
        );
        assert_eq!(plot.left() - rect.left(), COMPACT_LABEL_W);
        assert_eq!(plot.right(), rect.right(), "no right-hand gutter on the phone");
    }

    fn px(img: &RgbaImage, x: f32, y: f32) -> [u8; 4] {
        img.get_pixel(x.round() as u32, y.round() as u32).0
    }

    #[test]
    fn mobile_live_roll_clips_old_notes_outside_the_pitch_window() {
        let note = |age_s, midi| {
            RollColumn {
                pitch: Some(PitchPoint {
                    midi:  Midi(midi),
                    level: 1.0,
                }),
                ..column(age_s)
            }
        };
        let columns = vec![
            note(8.0, 57.0),
            note(6.0, 57.0),
            column(5.0),
            note(4.0, 64.0),
            note(2.0, 64.0),
        ];
        let (img, map) = render(columns, Gutters::LiveMobile, (60.0, 74.0), LIVE, true);
        let line_at = |age, y| {
            let [red, green, _, _] = px(&img, map.x_of(age), y);
            green.saturating_sub(red) > 40
        };
        assert!(line_at(3.0, map.y_of(64.0)), "the in-range E4 is visible");
        assert!(
            !line_at(7.0, map.plot().bottom() - 1.0),
            "the off-screen A3 must remain below the plot"
        );
    }

    /// A frozen 10 s take, the window on all of it, the playhead `playhead_t` into it.
    fn frozen(playhead_t: f32) -> TimeAxis {
        TimeAxis {
            near_s:     playhead_t - 10.0,
            far_s:      playhead_t,
            zero_age_s: playhead_t,
            mode:       RollMode::Frozen,
        }
    }

    /// REGRESSION: the playhead is drawn with the line **off**, and over a rest.
    ///
    /// It used to be the tail end of the melody line's painter, so it went wherever the
    /// line went — off while a take is being marked (the line is hidden by design then,
    /// `app::take_marks`), and off over any stretch without a single pitch. Both are when
    /// the user most needs to see how far the take has got.
    #[test]
    fn the_playhead_is_drawn_without_the_line_and_over_a_rest() {
        // 5 s of a still-playing take, all of it a rest: no pitch, no heat. Odd on purpose:
        // the ruler steps by 2 s here, and a playhead on one of its lines would let the
        // test watch the line instead.
        let columns: Vec<RollColumn<'static>> = (0..313).map(|i| column((312 - i) as f32 * 0.016)).collect();
        let (img, map) = render(columns, Gutters::NamesAndMeter, (53.0, 79.0), frozen(5.0), false);
        let plot = map.plot();
        let head_x = map.x_of(0.0);
        assert!(
            plot.left() < head_x && head_x < plot.right(),
            "playhead off the plot"
        );
        assert!(
            time_ticks(map).0.iter().all(|(x, _)| (x - head_x).abs() > 20.0),
            "a ruler line sits on the playhead"
        );

        // The column 15 px to the right is the not-yet-played future: the same rows, the
        // same grid, nothing else — so any row that differs at the playhead is the playhead.
        let rows = (plot.top() as u32 + 2)..(plot.bottom() as u32 - 2);
        let marked = |x: f32| {
            rows.clone()
                .filter(|&y| px(&img, x, y as f32) != px(&img, head_x + 15.0, y as f32))
                .count()
        };
        let best = [-1.5f32, -1.0, -0.5, 0.0, 0.5]
            .iter()
            .map(|dx| marked(head_x + dx))
            .max()
            .unwrap();
        assert!(
            best as f32 > 0.9 * rows.len() as f32,
            "the playhead at x={head_x:.1} marks {best} of {} rows — it is not drawn with the \
             line off",
            rows.len()
        );
    }

    /// The ruler's numbers are painted **over** the heat, not under it.
    ///
    /// Under it, a label vanishes wherever something sounded in the bottom rows — the
    /// ruler then reads only across the rests, which is where nobody needs it.
    #[test]
    fn the_ruler_labels_read_over_the_heat() {
        // A plot drowned in heat: every bin at full scale, every column of a whole take,
        // oldest → newest as the renderer takes them.
        static LOUD: [f32; 97] = [1.0; 97];
        let columns: Vec<RollColumn<'static>> = (0..625)
            .map(|i| {
                RollColumn {
                    heat: &LOUD,
                    ..column((624 - i) as f32 * 0.016)
                }
            })
            .collect();
        let (img, map) = render(columns, Gutters::NamesAndMeter, (53.0, 79.0), frozen(10.0), false);
        let plot = map.plot();

        let (ticks, _) = time_ticks(map);
        assert!(ticks.len() >= 3, "a 10 s window has a ruler");
        for (x, label) in ticks {
            // The label's box, as `draw_time_grid_labels` places it: right of the line,
            // sitting on the plot's bottom edge. The heat there is a bright blue; the
            // label is a dim grey — so dark ink inside the box is the label showing.
            let ink = (0..14)
                .flat_map(|dx| (3..12).map(move |dy| (x + 3.0 + dx as f32, plot.bottom() - dy as f32)))
                .filter(|&(x, y)| px(&img, x, y)[1] < 140)
                .count();
            assert!(
                ink >= 4,
                "the ruler's \"{label}s\" is painted out by the heat ({ink} px of ink)"
            );
        }
    }

    /// REGRESSION: columns past the window's edges stay out of the label gutters.
    ///
    /// The take roll hands in a cull margin either side of its window so the line can
    /// enter and leave it. Unclipped, that margin was painted over the note names — at a
    /// one-second window a tenth of a second is wider than either gutter.
    #[test]
    fn columns_past_the_edges_stay_out_of_the_gutters() {
        static LOUD: [f32; 97] = [1.0; 97];
        // One second on screen (4..5 s of a take), columns from 3.9 to 5.1 s — the margin.
        let time = TimeAxis {
            near_s:     5.0,
            far_s:      6.0,
            zero_age_s: 10.0,
            mode:       RollMode::Frozen,
        };
        let columns: Vec<RollColumn<'static>> = (0..76)
            .map(|i| {
                RollColumn {
                    heat: &LOUD,
                    pitch: Some(PitchPoint {
                        midi:  Midi(66.0),
                        level: 1.0,
                    }),
                    ..column(6.1 - i as f32 * 0.016)
                }
            })
            .collect();
        let (img, map) = render(columns, Gutters::NamesAndMeter, (53.0, 79.0), time, true);
        let plot = map.plot();

        // Heat is blue well above red; nothing else in a gutter is — the left names are
        // grey, and the right meter's text starts 6 px past the plot.
        let heat_like = |x: f32, y: f32| {
            let p = px(&img, x, y);
            p[2] as i32 - p[0] as i32 > 80
        };
        let rows = (plot.top() as i32 + 1)..(plot.bottom() as i32 - 1);
        let left = (plot.left() as i32 - 40..plot.left() as i32 - 1)
            .flat_map(|x| rows.clone().map(move |y| (x as f32, y as f32)))
            .filter(|&(x, y)| heat_like(x, y))
            .count();
        let right = (plot.right() as i32 + 1..plot.right() as i32 + 5)
            .flat_map(|x| rows.clone().map(move |y| (x as f32, y as f32)))
            .filter(|&(x, y)| heat_like(x, y))
            .count();
        assert_eq!(
            (left, right),
            (0, 0),
            "heat painted into the gutters (left, right) — over the note names"
        );
    }

    /// The right-hand meter reads a column **on screen**, on **that column's own grid**.
    ///
    /// Two old faults, one test, because they are the same question — "which energy is
    /// this label coloured by":
    ///
    /// - the take roll hands in columns a cull margin past the window's right edge, and
    ///   the meter took the newest of all of them — lighting a note from a moment that is
    ///   nowhere on the plot;
    /// - the meter mapped bins with the bank's span and ignored [`RollColumn::grid`], so on
    ///   the salience layer (a grid of its own) it lit some other note than the heat
    ///   beside it showed.
    #[test]
    fn the_meter_reads_the_column_on_screen_on_its_own_grid() {
        // Salience-style grid: C1 (24) up, 10 bins a semitone, a single peak at A4.
        static SALIENCE: std::sync::LazyLock<Vec<f32>> = std::sync::LazyLock::new(|| {
            let mut data = vec![0.0; 700];
            data[(69 - 24) * 10] = 1.0;
            data
        });
        // Bank-grid column (97 bins = 1 per semitone over 12..=108) peaking at E5.
        static OFF_SCREEN: std::sync::LazyLock<Vec<f32>> = std::sync::LazyLock::new(|| {
            let mut data = vec![0.0; 97];
            data[76 - 12] = 1.0;
            data
        });
        // Window ends one second before the playhead; the E5 column sits just past that
        // edge, in the cull margin, and is the newest column handed in.
        let time = TimeAxis {
            near_s:     1.0,
            far_s:      9.0,
            zero_age_s: 9.0,
            mode:       RollMode::Frozen,
        };
        let columns = vec![
            RollColumn {
                heat: SALIENCE.as_slice(),
                grid: Some(HeatGrid {
                    min_midi:          Midi(24.0),
                    bins_per_semitone: 10.0,
                }),
                ..column(1.2)
            },
            RollColumn {
                heat: OFF_SCREEN.as_slice(),
                ..column(0.95)
            },
        ];
        let (img, map) = render(columns, Gutters::NamesAndMeter, (62.0, 80.0), time, false);
        let plot = map.plot();

        // Bright cyan ink in a row's right-hand label = the meter lit that note.
        let lit = |midi: f32| {
            let y = map.y_of(midi);
            (0..30)
                .flat_map(|dx| (-4..=4).map(move |dy| (plot.right() + 6.0 + dx as f32, y + dy as f32)))
                .filter(|&(x, y)| {
                    let p = px(&img, x, y);
                    p[1] > 170 && p[2] > 200
                })
                .count()
        };
        assert!(
            lit(69.0) > 0,
            "A4 is what the on-screen column holds, on its own grid — the meter left it dark"
        );
        assert_eq!(
            lit(76.0),
            0,
            "E5 lives only in a column past the window's edge — the meter lit it anyway"
        );
    }
}
