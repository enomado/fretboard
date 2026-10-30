//! RON persistence of UI + audio preferences between sessions.
//!
//! Storage goes through eframe's built-in `Storage` (enabled via the
//! `persistence` feature). On native eframe writes a RON file under the
//! platform config dir; on web it uses `localStorage`. `eframe::get_value` /
//! `set_value` serialize with RON, so "persist via RON" is satisfied without a
//! hand-rolled file path.
//!
//! Load is fail-soft: a parse failure (schema drift across versions, corrupt
//! file) yields `None` and the app falls back to its defaults. These are user
//! preferences, not invariant data — losing them on a breaking change is
//! acceptable and strictly better than refusing to start.

use eframe::CreationContext;

use super::{
    App,
    LiveChartKind,
    ScaleKind,
    TuningKind,
    WorkspaceTab,
};
use crate::audio::types::{
    AnalysisSettings,
    DroneState,
};
use crate::core_types::note::Note;
use crate::core_types::pitch::PNote;
use crate::core_types::scale_detect::ensemble::ScaleFinderConfig;

/// Everything we carry across sessions. Owns a snapshot of the audio engine's
/// settings (the engine itself is rebuilt fresh each launch) plus the UI
/// selections and the docking layout.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct PersistentState {
    tuning_kind:       TuningKind,
    scale_kind:        ScaleKind,
    root_note:         Note,
    live_chart:        LiveChartKind,
    // PNote serializes as the same raw integer as the old usize field, but rejects
    // corrupt values during RON parsing, where the existing fail-soft policy applies.
    test_note_midi:    PNote,
    #[serde(default)]
    scale_finder:      ScaleFinderConfig,
    analysis_settings: AnalysisSettings,
    input_gain:        f32,
    monitor_enabled:   bool,
    monitor_gain:      f32,
    selected_input_id: Option<String>,
    /// Состояние дрон-плеера (набор нот, режим, темп). `serde(default)` — мягкая
    /// миграция: в RON прошлых версий поля нет, берём дефолтный дрон.
    #[serde(default)]
    drone:             DroneState,
    workspace_tree:    egui_tiles::Tree<WorkspaceTab>,
    /// Активная панель мобильного (Android) экрана. `serde(default)` — мягкая
    /// миграция со старых RON без этого поля: берём снейл (прежнее поведение).
    #[serde(default = "default_mobile_panel")]
    mobile_panel:      WorkspaceTab,
}

/// Дефолт `mobile_panel` для мягкой миграции старых RON — снейл, т.е. ровно тот
/// экран, что мобильная сборка показывала до появления селектора панелей.
fn default_mobile_panel() -> WorkspaceTab {
    WorkspaceTab::ResonatorSnail
}

impl App {
    /// Read persisted preferences from eframe storage, if any survived parsing.
    pub(super) fn load_persistent(cc: &CreationContext) -> Option<PersistentState> {
        let storage = cc.storage?;
        eframe::get_value(storage, eframe::APP_KEY)
    }

    /// Overwrite defaults with persisted preferences and push the audio-related
    /// ones into the freshly-built engine. Called once, right after `App::new`
    /// constructs the default state, so any field absent from an older RON file
    /// keeps its default.
    pub(super) fn apply_persistent(&mut self, state: PersistentState) {
        self.tuning_kind = state.tuning_kind;
        self.scale_kind = state.scale_kind;
        self.root_note = state.root_note;
        self.live_chart = state.live_chart;
        self.scale_finder = state.scale_finder;
        self.test_note_midi = state.test_note_midi;
        self.workspace_tree = Some(state.workspace_tree);
        self.mobile_panel = state.mobile_panel;

        // The engine is the source of truth for these at runtime (the App reads
        // them back through getters), so restore them there rather than caching
        // copies on the App. A stale `selected_input_id` (device unplugged since
        // last session) is handled by the engine — it reports an error status
        // instead of panicking.
        self.audio.set_analysis_settings(state.analysis_settings);
        self.audio.set_input_gain(state.input_gain);
        self.audio.set_monitor_enabled(state.monitor_enabled);
        self.audio.set_monitor_gain(state.monitor_gain);
        self.audio.set_selected_input_id(state.selected_input_id);
        self.audio.set_drone_state(state.drone);
    }

    /// Snapshot the current state for eframe to serialize to RON. The docking
    /// tree must exist by the time `save` runs (the renderer always puts it
    /// back after each frame), so `unwrap` is the contract, not a fallback.
    pub(super) fn snapshot_persistent(&self) -> PersistentState {
        PersistentState {
            tuning_kind:       self.tuning_kind,
            scale_kind:        self.scale_kind,
            root_note:         self.root_note,
            live_chart:        self.live_chart,
            test_note_midi:    self.test_note_midi,
            scale_finder:      self.scale_finder,
            analysis_settings: self.audio.analysis_settings(),
            input_gain:        self.audio.input_gain(),
            monitor_enabled:   self.audio.monitor_enabled(),
            monitor_gain:      self.audio.monitor_gain(),
            selected_input_id: self.audio.selected_input_id(),
            drone:             self.audio.drone_state(),
            workspace_tree:    self.workspace_tree.clone().unwrap(),
            mobile_panel:      self.mobile_panel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PersistentState;
    use crate::app::workspace::default_workspace_tree;
    use crate::audio::types::{
        AnalysisSettings,
        PitchFrontend,
    };
    use crate::core_types::note::Note;
    use crate::core_types::pitch::PNote;
    use crate::core_types::scale_detect::ensemble::ScaleFinderConfig;

    // Guards the RON wire contract: every persisted field (incl. the
    // egui_tiles tree and the audio settings) must round-trip. If a field
    // loses its serde derive this fails to compile or to deserialize.
    #[test]
    fn persistent_state_round_trips_through_ron() {
        let mut settings = AnalysisSettings::default();
        settings.resonator.frontend = PitchFrontend::SpectralYin;
        let state = PersistentState {
            tuning_kind:       super::TuningKind::MinorThirds,
            scale_kind:        super::ScaleKind::Dorian,
            root_note:         Note::G,
            live_chart:        super::LiveChartKind::Fft,
            test_note_midi:    PNote::new(37).unwrap(),
            scale_finder:      ScaleFinderConfig::default(),
            analysis_settings: settings,
            input_gain:        1.5,
            monitor_enabled:   true,
            monitor_gain:      0.25,
            selected_input_id: Some("pulse::@DEFAULT_SOURCE@".to_owned()),
            drone:             crate::audio::types::DroneState::default(),
            workspace_tree:    default_workspace_tree(),
            mobile_panel:      super::WorkspaceTab::PitchRoll,
        };

        let ron = ron::ser::to_string(&state).unwrap();
        let back: PersistentState = ron::from_str(&ron).unwrap();

        // eframe uses this same RON snapshot on desktop and Android. An old
        // detector name must not discard the entire saved state on load.
        assert!(ron.contains("frontend:SpectralYin"));
        let legacy = ron.replace("frontend:SpectralYin", "frontend:YinFft");
        let migrated: PersistentState = ron::from_str(&legacy).unwrap();
        assert_eq!(
            migrated.analysis_settings.resonator.frontend,
            PitchFrontend::SpectralYin
        );
        assert_eq!(migrated.input_gain, state.input_gain);
        assert_eq!(migrated.root_note, state.root_note);
        assert!(migrated.mobile_panel == super::WorkspaceTab::PitchRoll);
        assert!(migrated.workspace_tree == state.workspace_tree);

        let legacy = ron.replace("frontend:SpectralYin", "frontend:PeakComb");
        let migrated: PersistentState = ron::from_str(&legacy).unwrap();
        assert_eq!(
            migrated.analysis_settings.resonator.frontend,
            PitchFrontend::default()
        );
        assert_eq!(migrated.input_gain, state.input_gain);
        assert_eq!(migrated.root_note, state.root_note);
        assert!(migrated.mobile_panel == super::WorkspaceTab::PitchRoll);
        assert!(migrated.workspace_tree == state.workspace_tree);
        let saved = ron::ser::to_string(&migrated).unwrap();
        assert!(saved.contains("frontend:ResonatorBank"));
        assert!(!saved.contains("PeakComb"));

        assert_eq!(back.test_note_midi, PNote::new(37).unwrap());
        // Legacy usize RON is an unadorned integer. Keep reading that shape while
        // rejecting both invalid MIDI and values that used to wrap through `as u8`.
        assert!(ron.contains("test_note_midi:37"));
        for midi in [0, 127] {
            let old = ron.replace("test_note_midi:37", &format!("test_note_midi:{midi}"));
            let loaded: PersistentState = ron::from_str(&old).unwrap();
            assert_eq!(loaded.test_note_midi.as_u8(), midi);
        }
        for midi in [128, 255, 256, 293, 65536, usize::MAX] {
            let corrupt = ron.replace("test_note_midi:37", &format!("test_note_midi:{midi}"));
            assert!(ron::from_str::<PersistentState>(&corrupt).is_err(), "MIDI {midi}");
        }
        assert_eq!(back.root_note, Note::G);
        assert_eq!(back.selected_input_id.as_deref(), Some("pulse::@DEFAULT_SOURCE@"));
        assert!(back.monitor_enabled);
        // WorkspaceTab не выводит Debug — сравниваем через `==`, а не assert_eq.
        assert!(back.mobile_panel == super::WorkspaceTab::PitchRoll);
        assert_eq!(
            back.analysis_settings.resonator.min_midi,
            AnalysisSettings::default().resonator.min_midi
        );

        // The docking layout must survive too: same tile count and same set of
        // panes after the round-trip, not just a syntactically valid tree.
        let before = &state.workspace_tree;
        let after = &back.workspace_tree;
        assert_eq!(after.tiles.len(), before.tiles.len());
        let mut before_panes: Vec<_> = before.tiles.tiles().filter_map(pane_kind).collect();
        let mut after_panes: Vec<_> = after.tiles.tiles().filter_map(pane_kind).collect();
        before_panes.sort();
        after_panes.sort();
        assert_eq!(after_panes, before_panes);
        assert!(!after_panes.is_empty());
    }

    fn pane_kind(tile: &egui_tiles::Tile<super::WorkspaceTab>) -> Option<String> {
        match tile {
            egui_tiles::Tile::Pane(pane) => Some(format!("{:?}", pane.label())),
            egui_tiles::Tile::Container(_) => None,
        }
    }

    /// Dependency upgrades must read the old layout, including the root ID,
    /// split proportions, tab order, active tab and hidden panes.
    #[test]
    fn workspace_layout_from_egui_tiles_0_17_1_still_loads() {
        use super::WorkspaceTab;

        let old: egui_tiles::Tree<WorkspaceTab> = ron::from_str(include_str!(
            "../../tests/fixtures/workspace_egui_tiles_0_17_1.ron"
        ))
        .unwrap();

        let mut tiles = egui_tiles::Tiles::default();
        let controls = tiles.insert_pane(WorkspaceTab::Controls);
        let staff = tiles.insert_pane(WorkspaceTab::Staff);
        let roll = tiles.insert_pane(WorkspaceTab::PitchRoll);
        let mut tabs = egui_tiles::Tabs::new(vec![controls, staff]);
        tabs.set_active(staff);
        let left = tiles.insert_container(tabs);
        let root = tiles.insert_container(egui_tiles::Linear::new_binary(
            egui_tiles::LinearDir::Horizontal,
            [left, roll],
            0.3,
        ));
        let mut expected =
            egui_tiles::Tree::new(eframe::egui::Id::unique("fretboard_workspace_tree"), root, tiles);
        expected.set_visible(controls, false);

        assert!(
            old == expected,
            "saved workspace layout changed during egui upgrade"
        );
    }
}
