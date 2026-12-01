use eframe::egui::{
    self,
    Color32,
    Frame,
    Margin,
    Stroke,
    Ui,
    vec2,
};

#[cfg(any(target_os = "android", test))]
use super::mobile_back::ShellRequest;
use super::{
    App,
    WorkspaceTab,
};
use crate::ui::tokens::color;

#[cfg(any(target_os = "android", test))]
pub(super) const MOBILE_SCREENS: [(WorkspaceTab, &str); 3] = [
    (WorkspaceTab::Tuner, "Tuner"),
    (WorkspaceTab::ResonatorSnail, "Snail"),
    (WorkspaceTab::PitchRoll, "Piano Roll"),
];

/// Раскрыт ли мобильный выбор панели — во временной памяти egui (состояние жеста, не
/// настройка). Один выбор на приложение — глобальный id, без привязки к месту в дереве;
/// его же сворачивает кнопка «назад» (`mobile_back`).
#[cfg(any(target_os = "android", test))]
pub(super) fn picker_open_id() -> egui::Id {
    egui::Id::unique("mobile_panel_picker_open")
}

/// How much of the window the system bars cover, in points — the activity's report on
/// the device; the insets supplied by the harness in host tests.
#[cfg(target_os = "android")]
fn system_bar_insets(ctx: &egui::Context) -> Margin {
    crate::android_insets::insets(ctx)
}

#[cfg(all(test, not(target_os = "android")))]
fn system_bar_insets(ctx: &egui::Context) -> Margin {
    ctx.input(|input| input.safe_area_insets().0.into())
}

#[cfg(any(target_os = "android", test))]
pub(super) fn mobile_settings_page(ui: &mut Ui, title: &'static str, content: impl FnOnce(&mut Ui)) -> bool {
    use crate::ui::segmented::SegmentedButton;
    use crate::ui::tokens::{
        radius,
        space,
    };

    const HEADER_H: f32 = 48.0;
    let mut done = false;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), HEADER_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(egui::RichText::new(title).size(22.0).color(color::TEXT_HEADING));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui
                    .add(
                        SegmentedButton::new("Done", true)
                            .height(HEADER_H)
                            .min_width(80.0),
                    )
                    .clicked();
            });
        },
    );
    ui.add_space(8.0);
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    egui::ScrollArea::vertical().id_salt(title).show(ui, |ui| {
        Frame::new()
            .fill(color::PANEL_FILL)
            .corner_radius(radius::PANEL)
            .stroke(Stroke::new(1.0, color::CARD_STROKE))
            .inner_margin(space::TOUCH_CARD_PAD)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                content(ui);
            });
    });
    done
}

pub(super) struct WorkspaceBehavior<'a> {
    app: &'a mut App,
}

impl egui_tiles::Behavior<WorkspaceTab> for WorkspaceBehavior<'_> {
    fn pane_ui(
        &mut self,
        ui: &mut Ui,
        tile_id: egui_tiles::TileId,
        pane: &mut WorkspaceTab,
    ) -> egui_tiles::UiResponse {
        let pane_padding = 8;
        let pane_padding_f = f32::from(pane_padding);
        let pane_rect = ui.max_rect();
        ui.painter().rect_filled(pane_rect, 0.0, color::PANEL_FILL);

        egui::ScrollArea::both()
            .id_salt(("workspace_pane_scroll", tile_id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::same(pane_padding))
                    .show(ui, |ui| {
                        let min_size = pane_rect.size() - vec2(pane_padding_f * 2.0, pane_padding_f * 2.0);
                        ui.set_min_size(vec2(min_size.x.max(0.0), min_size.y.max(0.0)));

                        self.app.draw_workspace_tab(ui, *pane);
                    });
            });

        egui_tiles::UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &WorkspaceTab) -> egui::WidgetText {
        pane.label().into()
    }

    fn is_tab_closable(
        &self,
        _tiles: &egui_tiles::Tiles<WorkspaceTab>,
        _tile_id: egui_tiles::TileId,
    ) -> bool {
        // Каждая вкладка несёт «крестик». Закрытие = `tiles.remove(id)`
        // (так же делает встроенная кнопка egui_tiles); снова открыть —
        // через меню «Panels» в верхней панели. См. `open_workspace_tab`.
        true
    }

    fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
        egui_tiles::SimplificationOptions {
            all_panes_must_have_tabs: true,
            ..egui_tiles::SimplificationOptions::default()
        }
    }

    fn tab_bar_color(&self, _visuals: &egui::Visuals) -> Color32 {
        color::TAB_BAR_BG
    }

    fn tab_bg_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<WorkspaceTab>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> Color32 {
        // Активный таб носит тот же акцент, что и выбранная пилюля (`ui::segmented`),
        // а вот idle у табов свой — темнее пилюльного, чтобы полоса табов читалась
        // как фон, а не как ряд кнопок.
        if state.active {
            color::ACCENT_FILL
        } else {
            color::TAB_IDLE_FILL
        }
    }

    fn tab_outline_stroke(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<WorkspaceTab>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> Stroke {
        Stroke::new(
            1.0_f32,
            if state.active {
                color::ACCENT_STROKE
            } else {
                color::TAB_IDLE_STROKE
            },
        )
    }

    fn tab_bar_hline_stroke(&self, _visuals: &egui::Visuals) -> Stroke {
        Stroke::new(1.0_f32, color::TAB_HLINE)
    }

    fn tab_text_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<WorkspaceTab>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> Color32 {
        if state.active {
            color::TAB_TEXT_ACTIVE
        } else {
            color::TAB_TEXT_IDLE
        }
    }
}

impl App {
    /// Единый диспетчер «панель → её отрисовка». Один источник истины для набора
    /// панелей: им пользуется и десктопный воркспейс (в `pane_ui`), и мобильный
    /// путь (одна панель на весь экран). Добавил панель в `WorkspaceTab` —
    /// добавь ветку здесь, и она сразу доступна на обеих платформах.
    pub(super) fn draw_workspace_tab(&mut self, ui: &mut Ui, tab: WorkspaceTab) {
        match tab {
            WorkspaceTab::Controls => self.draw_controls(ui),
            WorkspaceTab::TakeRecorder => self.draw_take_recorder_card(ui),
            WorkspaceTab::FretboardControls => self.draw_fretboard_controls(ui),
            WorkspaceTab::InputScope => self.draw_input_scope_card(ui),
            WorkspaceTab::ConfigGeneral => self.draw_general_config_card(ui),
            WorkspaceTab::ConfigFft1 => self.draw_fft1_config_card(ui),
            WorkspaceTab::ConfigResonatorFft => self.draw_resonator_fft_config_card(ui),
            WorkspaceTab::Tuner | WorkspaceTab::LiveAnalysis => self.draw_tuner_card(ui),
            WorkspaceTab::ScaleFinder => self.draw_scale_finder_card(ui),
            WorkspaceTab::ResonatorBank => self.draw_resonator_bank_card(ui),
            WorkspaceTab::ResonatorSnail => self.draw_resonator_snail_card(ui),
            WorkspaceTab::ResonatorWaterfall => self.draw_resonator_waterfall_card(ui),
            WorkspaceTab::Fretboard => self.draw_fretboard_card(ui),
            WorkspaceTab::Drone => self.draw_drone_card(ui),
            WorkspaceTab::Staff => self.draw_staff_card(ui),
            WorkspaceTab::PitchRoll => self.draw_pitch_roll_card(ui),
        }
    }

    /// Основные экраны видны сразу. Прочие инструменты доступны через Panels,
    /// состояние этого меню живёт только до выбора панели или кнопки «назад».
    #[cfg(any(target_os = "android", test))]
    fn draw_mobile_panel_picker(&mut self, ui: &mut Ui) -> bool {
        use crate::ui::segmented::SegmentedButton;
        use crate::ui::tokens::space;

        let open_id = picker_open_id();
        let open = ui.data_mut(|data| *data.get_temp_mut_or_default::<bool>(open_id));
        let width = ui.available_width();
        let mut show_tools = open;
        ui.horizontal(|ui| {
            let gap = 4.0;
            ui.spacing_mut().item_spacing.x = gap;
            let panels_width = 70.0;
            // Piano Roll needs a little more width than the two short names at 320 dp.
            let piano_roll_extra = 22.0;
            let screen_width = (width - panels_width - 3.0 * gap - piano_roll_extra) / 3.0;
            for (tab, label) in MOBILE_SCREENS {
                let extra = if tab == WorkspaceTab::PitchRoll {
                    piano_roll_extra
                } else {
                    0.0
                };
                let button = SegmentedButton::new(label, self.mobile_panel == tab)
                    .horizontal_padding(8.0)
                    .min_width(screen_width + extra)
                    .height(48.0);
                if ui.add(button).clicked() {
                    self.open_mobile_panel(tab);
                    show_tools = false;
                }
            }
            if ui
                .add(
                    SegmentedButton::new("Panels", open)
                        .font_size(13.0)
                        .horizontal_padding(8.0)
                        .min_width(panels_width)
                        .height(48.0),
                )
                .clicked()
            {
                show_tools = !open;
            }
        });

        let tools_visible = show_tools;
        if tools_visible {
            // Плитки в колонку шириной не меньше MIN_TILE_W (на 360-dp экране — две),
            // а ряд переносится: самая длинная подпись («Config Resonator FFT»,
            // ≈172 dp пилюлей) шире половины узкого экрана и уходит на свою строку,
            // а не за правый край. Каждая плитка — одиночный виджет, так что
            // wrapped-ряд не раздувает ширину (GOTCHA_egui_layout_width_doubling).
            const MIN_TILE_W: f32 = 150.0;
            let gap = ui.spacing().item_spacing.x;
            let columns = (((width + gap) / (MIN_TILE_W + gap)).floor()).clamp(2.0, 4.0);
            let tile_w = (width - gap * (columns - 1.0)) / columns;
            egui::ScrollArea::vertical()
                .id_salt("mobile_tools")
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for tab in WorkspaceTab::ALL
                            .into_iter()
                            .filter(|tab| !MOBILE_SCREENS.iter().any(|(screen, _)| screen == tab))
                        {
                            let tile = SegmentedButton::new(tab.label(), tab == self.mobile_panel)
                                .min_width(tile_w)
                                .height(space::TOUCH_H);
                            if ui.add(tile).clicked() {
                                self.open_mobile_panel(tab);
                                show_tools = false;
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                });
        }
        if show_tools != open {
            ui.data_mut(|data| data.insert_temp(open_id, show_tools));
        }
        ui.add_space(6.0);
        tools_visible
    }

    #[cfg(target_os = "android")]
    pub(super) fn render(&mut self, ui: &mut Ui) {
        // Frame heartbeat: if these numbers keep climbing in logcat the eframe
        // loop is alive (not frozen). Logged every 30th frame to stay readable.
        {
            use std::sync::atomic::{
                AtomicU64,
                Ordering,
            };
            static FRAME: AtomicU64 = AtomicU64::new(0);
            let n = FRAME.fetch_add(1, Ordering::Relaxed);
            if n.is_multiple_of(30) {
                crate::android_perm::alog(&format!("frame {n}"));
            }
        }

        // Mic permission is driven from here (the first real frame ⇒ the Activity
        // is resumed and can show the dialog). `request_record_audio` fires once.
        // On the rising edge of the grant we re-open capture, since the audio
        // engine's startup open happened before the user tapped "Allow" — on the
        // input the user chose (restored from the last session), not the default one,
        // which every launch used to switch to here.
        crate::android_perm::request_record_audio();
        let granted = crate::android_perm::record_audio_granted();
        if granted && !self.microphone_granted {
            self.audio.reopen_input();
        }
        self.microphone_granted = granted;

        if self.render_mobile_shell(ui) == ShellRequest::LeaveApp {
            crate::android_perm::move_task_to_back();
        }
    }

    /// Мобильная оболочка целиком. Отдельно от `render`, чтобы хостовые kittest-тесты гоняли ровно эту
    /// вёрстку на ширине телефона (JNI-часть `render` на хосте не собирается); по той же
    /// причине выход из приложения по «назад» она не делает сама, а возвращает просьбой.
    #[cfg(any(target_os = "android", test))]
    pub(super) fn render_mobile_shell(&mut self, ui: &mut Ui) -> ShellRequest {
        // До отрисовки: «назад» может свернуть пикер или сменить панель, и этот кадр
        // уже должен показать результат.
        let request = self.handle_mobile_back(ui.ctx());
        // The shell's own 8 dp margin, plus whatever the system bars cover: egui does not
        // know about them on Android (see `android_insets`), and the bottom row sat under
        // the navigation buttons.
        let margin = Margin::same(8) + system_bar_insets(ui.ctx());
        egui::CentralPanel::default()
            .frame(Frame::new().fill(color::TAB_BAR_BG).inner_margin(margin))
            .show(ui, |ui| {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(33));

                if self.draw_mobile_panel_picker(ui) {
                    return;
                }

                let tab = self.mobile_panel;
                match tab {
                    WorkspaceTab::Tuner => return self.draw_mobile_tuner(ui),
                    WorkspaceTab::ResonatorSnail => return self.draw_mobile_snail(ui),
                    WorkspaceTab::PitchRoll => return self.draw_mobile_pitch_roll(ui),
                    tab if tab.splits_on_phone() => return self.draw_mobile_split(ui, tab),
                    _ => {}
                }

                // Скролл в обе стороны, как у пейна на десктопе: панели рассчитаны
                // на десктопную ширину, и их ряды без переноса (поле имени дубля +
                // Record, клавиатура дрона, тональность нотного стана) шире 360 dp.
                // С одним вертикальным скроллом правый край молча обрезался —
                // кнопка за ним была недостижима. Внутренний max_rect ScrollArea
                // равен видимой области, поэтому «тянуться на оставшуюся высоту»
                // по-прежнему значит «до нижнего края экрана».
                egui::ScrollArea::both()
                    .id_salt(("mobile_panel_scroll", tab.label()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.draw_workspace_tab(ui, tab));
            });
        request
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn render(&mut self, ui: &mut Ui) {
        // Верхняя полоса-меню: реестр всех панелей (открыть/закрыть/сфокусировать)
        // + сброс раскладки. Закрывать можно и «крестиком» на самой вкладке.
        egui::Panel::top("workspace_menu_bar")
            .frame(
                Frame::new()
                    .fill(color::TAB_BAR_BG)
                    .inner_margin(Margin::symmetric(8, 4)),
            )
            .show(ui, |ui| {
                let tree = self.workspace_tree.get_or_insert_with(default_workspace_tree);
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("Panels", |ui| {
                        for tab in WorkspaceTab::ALL {
                            // Галочка = панель сейчас в дереве. Клик переключает:
                            // снять → закрыть, поставить → открыть (или сфокусировать).
                            let mut open = tree.tiles.find_pane(&tab).is_some();
                            if ui.checkbox(&mut open, tab.label()).changed() {
                                if open {
                                    open_workspace_tab(tree, tab);
                                } else {
                                    close_workspace_tab(tree, tab);
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("Reset layout").clicked() {
                            *tree = default_workspace_tree();
                            ui.close();
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin::same(8)))
            .show(ui, |ui| {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(33));

                // The tree is taken only while rendering and restored before returning.
                // App::new and persistence both supply it; absence is a broken invariant.
                let mut workspace_tree = self
                    .workspace_tree
                    .take()
                    .expect("workspace tree exists before render");
                workspace_tree.ui(&mut WorkspaceBehavior { app: self }, ui);
                self.workspace_tree = Some(workspace_tree);
            });
    }
}

/// Открыть панель `tab`. Если она уже в дереве — просто делаем её активной
/// (фокус), не создавая дубликат. Иначе вставляем новую вкладку в корневой
/// контейнер; на пустом/вырожденном дереве заворачиваем в свежий tabs-контейнер.
fn open_workspace_tab(tree: &mut egui_tiles::Tree<WorkspaceTab>, tab: WorkspaceTab) {
    if let Some(existing) = tree.tiles.find_pane(&tab) {
        tree.make_active(|id, _| id == existing);
        return;
    }

    let new_id = tree.tiles.insert_pane(tab);
    match tree.root {
        // Корень — контейнер: дописываем вкладку в конец (индекс клампится).
        Some(root) if matches!(tree.tiles.get(root), Some(egui_tiles::Tile::Container(_))) => {
            tree.move_tile_to_container(new_id, root, usize::MAX, false);
            tree.make_active(|id, _| id == new_id);
        }
        // Пустое дерево или «голая» панель в корне: собираем tabs-контейнер.
        _ => {
            let children = match tree.root {
                Some(root) => vec![root, new_id],
                None => vec![new_id],
            };
            tree.root = Some(tree.tiles.insert_tab_tile(children));
        }
    }
}

/// Закрыть панель `tab`: убираем её tile из дерева ровно как встроенный
/// «крестик» egui_tiles (`tiles.remove`); висячую ссылку в контейнере чистит
/// gc на следующем `ui()`.
fn close_workspace_tab(tree: &mut egui_tiles::Tree<WorkspaceTab>, tab: WorkspaceTab) {
    if let Some(id) = tree.tiles.find_pane(&tab) {
        tree.tiles.remove(id);
    }
}

pub(super) fn default_workspace_tree() -> egui_tiles::Tree<WorkspaceTab> {
    // Дефолт = все панели в одной полосе вкладок. Реестр панелей — `WorkspaceTab::ALL`.
    egui_tiles::Tree::new_tabs(
        egui::Id::unique("fretboard_workspace_tree"),
        WorkspaceTab::ALL.to_vec(),
    )
}

/// The phone shell, rendered by `egui_kittest` at phone sizes (logical px = dp).
///
/// Runs on the host: the JNI half of the Android `render` does not build here, but
/// [`App::render_mobile_shell`] — everything the phone draws — does. The engine has
/// no audio device ([`App::for_ui_test`]), so panels show their empty states, which
/// is also what a phone shows before the first frame of audio.
///
/// The harness also fails on any glyph no installed font can draw (kittest's
/// missing-glyph policy) and on an interactive widget with no accessible name, so
/// walking every panel doubles as a tofu and TalkBack check.
#[cfg(test)]
mod tests {
    use eframe::egui::os::OperatingSystem;
    use eframe::egui::{
        Rect,
        Role,
        Vec2,
        pos2,
        vec2,
    };
    use egui_kittest::Harness;
    use egui_kittest::kittest::{
        NodeT,
        Queryable,
    };

    use super::super::{
        App,
        WorkspaceTab,
    };
    use super::MOBILE_SCREENS;
    use crate::audio::types::MelodyFrame;
    use crate::core_types::pitch::Midi;
    use crate::ui::tokens::space;

    /// The narrowest common Android portrait and a large one, each also turned landscape.
    const PHONES: [Vec2; 4] = [
        vec2(360.0, 740.0),
        vec2(412.0, 915.0),
        vec2(740.0, 360.0),
        vec2(915.0, 412.0),
    ];

    fn phone(size: Vec2, tab: WorkspaceTab) -> Harness<'static, App> {
        let mut app = App::for_ui_test();
        app.mobile_panel = tab;
        phone_with(size, app)
    }

    /// The phone shell around an `app` the test has already set up.
    fn phone_with(size: Vec2, app: App) -> Harness<'static, App> {
        let mut harness = Harness::builder()
            .with_size(size)
            // A phone: the panels shared with the desktop size their targets and name
            // their gestures for a finger (`theme::is_touch_screen`).
            .with_os(OperatingSystem::Android)
            .with_context_setup(|ctx| {
                crate::ui::theme::install_fonts(ctx);
                crate::ui::theme::apply_theme(ctx);
            })
            // These tests never press back, the one source of a request (`mobile_back`'s
            // tests do, and look at it).
            .build_ui_state(
                |ui, app: &mut App| {
                    let _stay = app.render_mobile_shell(ui);
                },
                app,
            );
        // Live panels keep asking for repaints, so `run()` would never settle; a few
        // frames let every lazily-sized layout reach its steady state.
        harness.run_steps(4);
        harness
    }

    /// Every laid-out node with its rect (nodes without bounds have none to check).
    fn rects(harness: &Harness<'_, App>) -> Vec<(Role, String, Rect)> {
        harness
            .root()
            .children_recursive()
            .filter(|node| node.accesskit_node().bounding_box().is_some())
            .map(|node| {
                let ak = node.accesskit_node();
                // A plain label's text is its value, not its name.
                let text = ak.label().or_else(|| ak.value());
                (ak.role(), text.unwrap_or_default(), node.rect())
            })
            .collect()
    }

    /// REGRESSION: nothing is laid out past the right edge of a phone screen.
    ///
    /// The phone's panels are the desktop's, built for a wide pane; rows that never
    /// wrap (take name + Record, the drone keyboard's twelve keys, clef pills + key
    /// combo, the monitor row, the 340 dp device combo) ran past 360 dp, and the
    /// part past the edge was simply cut — Record and five keys per octave could
    /// not be reached. Vertical overflow is fine (the pane scrolls); a node right of
    /// the screen is a control the user has to find by panning sideways, if at all.
    #[test]
    fn every_panel_stays_inside_a_phone_screen() {
        for size in PHONES {
            for tab in WorkspaceTab::ALL {
                let harness = phone(size, tab);
                // Left too: a right-to-left row that does not fit spills leftwards,
                // over its caption and out of the card (the Take Roll switches did).
                let past: Vec<_> = rects(&harness)
                    .into_iter()
                    .filter(|(_, _, rect)| rect.right() > size.x + 0.5 || rect.left() < -0.5)
                    .collect();
                assert!(
                    past.is_empty(),
                    "{} at {size:?}: laid out past a screen edge: {past:?}",
                    tab.label()
                );
            }
        }
    }

    /// REGRESSION: no text is laid out over another text or a control on a phone.
    ///
    /// Card headers put the title column first and the status badge right-to-left in what
    /// was left; on 360–412 dp the column took the whole width and the badge ("waiting
    /// for input", "0 samples", the staff's "—") was painted over the subtitle — Input
    /// Scope, Resonator Bank/Waterfall, Scale Finder. Painted plot text has no node; that
    /// is `ui::plot_text`'s to test.
    #[test]
    fn no_text_is_laid_over_another_on_a_phone() {
        let mut failures = Vec::new();
        for size in PHONES {
            for tab in WorkspaceTab::ALL {
                let harness = phone_with(size, app_with_rolls(tab));
                let nodes = rects(&harness);
                let texts = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, (role, ..))| *role == Role::Label);
                let mut overlaps = Vec::new();
                for (i, (_, text, a)) in texts {
                    // Against every later label, and against every non-label node that is
                    // not a container of the label (a button's caption is its own label).
                    for (j, (role, other, b)) in nodes.iter().enumerate() {
                        let later_label = *role == Role::Label && j > i;
                        let control = matches!(
                            role,
                            Role::Button | Role::TextInput | Role::Slider | Role::CheckBox | Role::ComboBox
                        );
                        let overlap = a.intersect(*b);
                        if (later_label || control) && overlap.width() > 1.0 && overlap.height() > 1.0 {
                            overlaps.push(format!("'{text}' {a:?} × {role:?} '{other}' {b:?}"));
                        }
                    }
                }
                if !overlaps.is_empty() {
                    failures.push(format!("{} at {size:?}: {overlaps:#?}", tab.label()));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// The navigation stays one touch-sized row. Opening Panels exposes the
    /// remaining tools as touch-sized tiles, and picking one folds the menu back.
    #[test]
    fn picker_is_one_row_until_tapped_and_then_one_tap_from_every_panel() {
        let size = PHONES[0];
        let mut harness = phone(size, WorkspaceTab::ResonatorSnail);

        let header = harness.get_by_role_and_label(Role::Button, "Panels");
        assert!(header.rect().height() >= space::TOUCH_H, "{:?}", header.rect());
        assert!(
            harness.query_by_label("Drone").is_none(),
            "folded picker shows only the current panel"
        );

        header.click();
        harness.run_steps(2);
        for tab in WorkspaceTab::ALL.into_iter().chain([WorkspaceTab::Tuner]) {
            let label = mobile_tab_label(tab);
            let tile = harness.get_by_role_and_label(Role::Button, label);
            let rect = tile.rect();
            assert!(
                rect.height() >= space::TOUCH_H && rect.right() <= size.x && rect.bottom() <= size.y,
                "{}: tile {rect:?} is not a touch target on a {size:?} screen",
                tab.label()
            );
        }

        // Long names can take a whole row, and still fit the phone's width.
        let past: Vec<_> = rects(&harness)
            .into_iter()
            .filter(|(_, _, rect)| rect.right() > size.x + 0.5)
            .collect();
        assert!(
            past.is_empty(),
            "past the right edge with the picker open: {past:?}"
        );

        harness.get_by_role_and_label(Role::Button, "Drone").click();
        harness.run_steps(2);
        assert!(harness.state().mobile_panel == WorkspaceTab::Drone);
        assert!(
            harness.query_by_label("Resonator Bank").is_none(),
            "picking a panel folds the picker"
        );
        harness.get_by_role_and_label(Role::Button, "Panels");
    }

    #[test]
    fn mobile_tuner_shows_live_octaves_offsets_and_silence() {
        use std::f32::consts::TAU;

        use crate::audio::AudioEngine;
        use crate::audio::sample_rate::SampleRate;
        use crate::audio::test_rig::Rig;

        let rate = SampleRate(48_000);
        let mut rig = Rig::new(rate);
        let app = App::with_engine(
            AudioEngine::with_test_input(rig.links.clone()),
            Default::default(),
        );
        let mut harness = phone_with(vec2(320.0, 640.0), app);
        assert!(harness.state().mobile_panel == WorkspaceTab::Tuner);
        harness.get_by_label("Waiting for signal");

        let mut previous_right = 0.0;
        for label in ["Tuner", "Snail", "Piano Roll", "Panels"] {
            let rect = harness.get_by_role_and_label(Role::Button, label).rect();
            assert!(rect.left() >= previous_right && rect.right() <= 320.0 && rect.height() >= 48.0);
            previous_right = rect.right();
        }
        let left = harness.get_by_role_and_label(Role::Button, "Tuner").rect().left();
        assert!((left + previous_right - 320.0).abs() <= 1.0);

        let captures = std::env::var_os("FRETBOARD_TUNER_SCREENSHOTS").map(std::path::PathBuf::from);
        for (hz, note, expected_cents, direction) in [
            (220.0, "A3", 0.0, "In tune"),
            (440.0, "A4", 0.0, "In tune"),
            (252.7, "B3", 39.9, "Sharp"),
            (255.7, "C4", -39.7, "Flat"),
        ] {
            let samples: Vec<_> = (0..rate.0 * 3 / 5)
                .map(|n| 0.2 * (TAU * hz * n as f32 / rate.0 as f32).sin())
                .collect();
            rig.feed(&samples, rate);
            let pitch = harness.state().audio.tuner_pitch().unwrap().unwrap();
            assert!(
                (pitch.frequency_hz.0 - hz).abs() < 0.8,
                "{note} at {} Hz",
                pitch.frequency_hz.0
            );
            assert!(
                (pitch.cents - expected_cents).abs() < 4.0,
                "{note} at {} cents",
                pitch.cents
            );
            harness.run_steps(2);
            if let Some(dir) = &captures {
                harness
                    .render()
                    .unwrap()
                    .save(dir.join(format!("{note}.png")))
                    .unwrap();
            }
            let note_rect = harness.get_by_label(note).rect();
            assert!(
                (note_rect.center().x - 160.0).abs() <= 1.0,
                "{note}: {note_rect:?}"
            );
            harness.get_by_label(&format!("{:.1} Hz", pitch.frequency_hz.0));
            assert!(
                rects(&harness)
                    .iter()
                    .any(|(_, label, _)| label.starts_with(direction))
            );
        }

        rig.feed(&vec![0.0; rate.0 as usize / 3], rate);
        harness.run_steps(2);
        harness.get_by_label("Waiting for signal");
        assert!(harness.query_by_label("C4").is_none());

        for (tab, label) in [MOBILE_SCREENS[1], MOBILE_SCREENS[2], MOBILE_SCREENS[0]] {
            harness.get_by_role_and_label(Role::Button, label).click();
            harness.run_steps(2);
            assert!(harness.state().mobile_panel == tab);
        }
    }

    /// The fretboard card stands its neck up on a portrait phone (Stas, 2026-10-22:
    /// "гриф на телефоне рисовать вертикально") and keeps it lying in landscape.
    /// Whether its notes then fit is `fretboard_panel`'s geometry test; this pins
    /// that the phone actually gets that layout.
    #[test]
    fn fretboard_stands_up_on_a_portrait_phone() {
        for size in PHONES {
            let harness = phone(size, WorkspaceTab::Fretboard);
            let neck = harness.get_by_role_and_label(Role::Image, "Fretboard").rect();
            // Not just "taller than wide": the lying neck is 340 dp tall, which on a
            // 360 dp phone is taller than its ~314 dp width too. Standing, it is
            // over twice as tall as wide.
            let standing = neck.height() > 2.0 * neck.width();
            let lying = neck.width() > neck.height();
            let portrait = size.y > size.x;
            assert!(
                if portrait { standing } else { lying },
                "at {size:?} the neck {neck:?} lies the wrong way"
            );
        }
    }

    /// A sung phrase for the rolls: a slow G4–D5 scale with rests, one bank frame every
    /// 16 ms. Pitch only — the layout tests below are about where the rolls are, and the
    /// heat's rendering is `ui::pianoroll`'s to test.
    fn phrase(seconds: f64) -> Vec<MelodyFrame> {
        const NOTES: [f32; 8] = [67.0, 69.0, 71.0, 72.0, 74.0, 72.0, 71.0, 69.0];
        (1..=(seconds / 0.016) as u64)
            .map(|seq| {
                let t = seq as f64 * 0.016;
                let rest = t % 0.9 > 0.8;
                MelodyFrame {
                    seq,
                    t,
                    pitch: (!rest).then(|| Midi(NOTES[(t / 0.9) as usize % NOTES.len()])),
                    frontend: Default::default(),
                    raw_pitch: None,
                    reference_pitch: None,
                    level: if rest { 0.0 } else { 0.5 },
                    heat: Vec::new(),
                    salience: None,
                }
            })
            .collect()
    }

    /// The app with both rolls showing something: the live roll fed frame by frame, as
    /// the engine feeds it (its framing eases per update), and a 20 s take open in the
    /// take roll.
    fn app_with_rolls(tab: WorkspaceTab) -> App {
        let mut app = App::for_ui_test();
        app.mobile_panel = tab;
        for frame in phrase(9.0) {
            app.pitch_roll.update(vec![frame]);
        }
        app.take_roll
            .load_for_test("/testdata/phone_take.wav".into(), 20.0, phrase(20.0));
        app
    }

    /// The part of the screen the panel scrolls in: under the picker's row.
    fn pane(harness: &Harness<'_, App>, size: Vec2) -> Rect {
        let top = harness
            .get_by_role_and_label(Role::Button, "Panels")
            .rect()
            .bottom();
        Rect::from_min_max(pos2(0.0, top), pos2(size.x, size.y))
    }

    /// REGRESSION: the live roll is whole on the first screen, portrait and landscape.
    /// It was a fixed 360 px under its header — taller than a landscape phone's whole
    /// pane, so its bottom rows and its time ruler were never on screen with its top.
    #[test]
    fn the_live_roll_is_whole_on_the_first_screen() {
        for size in PHONES {
            let harness = phone_with(size, app_with_rolls(WorkspaceTab::PitchRoll));
            let roll = harness.get_by_role_and_label(Role::Image, "Pitch roll").rect();
            assert!(
                pane(&harness, size).contains_rect(roll),
                "at {size:?} the live roll {roll:?} runs off the first screen"
            );
        }
    }

    #[test]
    fn mobile_piano_roll_shows_live_notes_history_and_silence() {
        use std::f32::consts::TAU;

        use crate::audio::AudioEngine;
        use crate::audio::sample_rate::SampleRate;
        use crate::audio::test_rig::Rig;

        let rate = SampleRate(48_000);
        let mut rig = Rig::new(rate);
        let app = App::with_engine(
            AudioEngine::with_test_input(rig.links.clone()),
            Default::default(),
        );
        let size = vec2(320.0, 640.0);
        let mut harness = phone_with(size, app);
        harness.input_mut().safe_area_insets =
            Some(eframe::egui::SafeAreaInsets(eframe::egui::epaint::MarginF32 {
                left:   0.0,
                right:  0.0,
                top:    24.0,
                bottom: 48.0,
            }));
        harness.run_steps(2);
        switch_to(&mut harness, WorkspaceTab::PitchRoll);
        harness.get_by_label("Waiting for signal");
        assert!(harness.query_by_label("SWIPE′").is_none());
        let captures = std::env::var_os("FRETBOARD_PIANO_ROLL_SCREENSHOTS").map(std::path::PathBuf::from);
        for (hz, note) in [(220.0, "A3"), (261.626, "C4"), (329.628, "E4"), (440.0, "A4")] {
            if note == "A4" {
                rig.feed(&vec![0.0; rate.0 as usize], rate);
                harness.run_steps(2);
                harness.get_by_label("Waiting for signal");
            }
            let samples: Vec<_> = (0..rate.0 * 4 / 5)
                .map(|n| 0.2 * (TAU * hz * n as f32 / rate.0 as f32).sin())
                .collect();
            rig.feed(&samples, rate);
            harness.run_steps(24);
            harness.get_by_label(note);
        }

        let roll = harness.get_by_role_and_label(Role::Image, "Pitch roll").rect();
        let note = harness.get_by_label("A4").rect();
        let settings = harness
            .get_by_role_and_label(Role::Button, "Roll settings")
            .rect();
        assert!(note.right() < settings.left() && note.bottom() < roll.top());
        assert!(settings.bottom() <= roll.top());
        assert!(
            roll.width() >= 260.0 && roll.height() >= 390.0 && roll.bottom() <= 592.0,
            "{roll:?}"
        );
        if let Some(dir) = &captures {
            harness
                .render()
                .unwrap()
                .save(dir.join("320-phrase.png"))
                .unwrap();
        }

        tap_at(&mut harness, settings.center());
        harness.run_steps(2);
        assert!(
            harness
                .query_by_role_and_label(Role::Image, "Pitch roll")
                .is_none()
        );
        harness.get_by_role_and_label(Role::Button, "SWIPE′").click();
        harness.get_by_role_and_label(Role::Button, "manual").click();
        harness.get_by_role_and_label(Role::Button, "Done").click();
        harness.run_steps(2);
        harness.get_by_label("A4");

        for tab in [
            WorkspaceTab::Tuner,
            WorkspaceTab::ResonatorSnail,
            WorkspaceTab::PitchRoll,
        ] {
            switch_to(&mut harness, tab);
            harness.get_by_label("A4");
        }
        rig.feed(&vec![0.0; rate.0 as usize], rate);
        harness.run_steps(2);
        let waiting = harness.get_by_label("Waiting for signal").rect();
        assert!(waiting.right() < settings.left() && waiting.bottom() < roll.top());
        assert!(harness.query_by_label("A4").is_none());
        if let Some(dir) = &captures {
            harness.render().unwrap().save(dir.join("320-rest.png")).unwrap();
        }
    }

    /// REGRESSION: a finger can scroll the take recorder until the take roll is whole on
    /// screen, and the pane keeps a finger's strip beside it to scroll on by.
    ///
    /// The roll takes the drag itself (it pans the take), and it was a fixed 320 px — on a
    /// landscape phone taller than the whole ~270 px pane. Scrolled to, it covered every
    /// pixel a finger could land on, and the page could neither reach its bottom nor be
    /// scrolled back off it. Driven with real touches, from wherever the roll is not —
    /// which is exactly what a user has to find.
    #[test]
    fn the_take_roll_scrolls_into_view_whole_and_leaves_room_to_scroll_on() {
        use crate::app::touch_fingers::{
            Finger,
            gesture,
        };

        for size in PHONES {
            let mut harness = phone_with(size, app_with_rolls(WorkspaceTab::TakeRecorder));
            let pane = pane(&harness, size);
            let roll_rect =
                |harness: &Harness<'_, App>| harness.get_by_role_and_label(Role::Image, "Take roll").rect();
            for _ in 0..30 {
                let roll = roll_rect(&harness);
                if pane.contains_rect(roll) {
                    break;
                }
                // The lowest point of the pane the roll does not cover, in the roll's
                // column — where a thumb scrolling down lands. A fingertip's width clear
                // of the roll: egui hit-tests a touch with a radius
                // (`interaction.interact_radius`), so a press just beside the roll is the
                // roll's. Clear of the screen's bottom edge too, past the shell's margin.
                const CLEAR: f32 = 12.0;
                let free = ((pane.top() + CLEAR) as i32..(pane.bottom() - 2.0 * CLEAR) as i32)
                    .rev()
                    .map(|y| y as f32)
                    .find(|&y| y < roll.top() - CLEAR || y > roll.bottom() + CLEAR);
                let Some(y) = free else {
                    panic!("at {size:?} the take roll {roll:?} covers the whole pane {pane:?}");
                };
                let from = pos2(roll.center().x, y);
                gesture(&mut harness, &[(Finger::FIRST, from, from - vec2(0.0, 80.0))], 8);
                harness.run_steps(8);
                assert!(
                    roll_rect(&harness) != roll,
                    "at {size:?} dragging from {from:?} did not scroll the pane"
                );
            }
            let roll = roll_rect(&harness);
            assert!(
                pane.contains_rect(roll),
                "at {size:?} the take roll {roll:?} never came whole into the pane {pane:?}"
            );
            assert!(
                pane.height() - roll.height() >= space::TOUCH_H,
                "at {size:?} the take roll leaves {:.0} dp of a {:.0} dp pane to scroll on",
                pane.height() - roll.height(),
                pane.height()
            );
        }
    }

    /// The take roll's hint names the phone's gestures — the pinch, not ctrl/shift+wheel,
    /// which a phone does not have. (Its controls' size is
    /// `every_control_is_a_finger_target_on_a_phone`'s.)
    #[test]
    fn the_take_roll_hint_names_the_phone_gestures() {
        let size = PHONES[0];
        let harness = phone_with(size, app_with_rolls(WorkspaceTab::TakeRecorder));
        assert!(
            harness
                .query_by_label_contains("pinch sideways zooms time")
                .is_some()
        );
        assert!(harness.query_by_label_contains("wheel").is_none());
    }

    #[test]
    fn mobile_snail_spiral_and_settings_button_fit_before_scrolling() {
        for size in PHONES {
            let harness = phone(size, WorkspaceTab::ResonatorSnail);
            let spiral = harness
                .get_by_role_and_label(Role::Image, "Resonator spiral")
                .rect();
            let button = harness
                .get_by_role_and_label(Role::Button, "Snail settings")
                .rect();
            let pane = pane(&harness, size);
            assert!(pane.contains_rect(spiral) && pane.contains_rect(button));
            assert!(spiral.width() == spiral.height() && spiral.height() >= 200.0);
            assert!(button.top() > spiral.bottom() && button.height() >= 48.0);
            assert!(harness.query_by_label("Spread").is_none());
        }
    }

    #[test]
    fn mobile_snail_keeps_the_live_pitch_and_opens_settings_separately() {
        use std::f32::consts::TAU;

        use crate::audio::AudioEngine;
        use crate::audio::sample_rate::SampleRate;
        use crate::audio::test_rig::Rig;

        let rate = SampleRate(48_000);
        let mut rig = Rig::new(rate);
        let app = App::with_engine(
            AudioEngine::with_test_input(rig.links.clone()),
            Default::default(),
        );
        let mut harness = phone_with(vec2(320.0, 640.0), app);
        harness.input_mut().safe_area_insets =
            Some(eframe::egui::SafeAreaInsets(eframe::egui::epaint::MarginF32 {
                left:   0.0,
                right:  0.0,
                top:    24.0,
                bottom: 48.0,
            }));

        let samples: Vec<_> = (0..rate.0 / 2)
            .map(|n| 0.2 * (TAU * 440.0 * n as f32 / rate.0 as f32).sin())
            .collect();
        rig.feed(&samples, rate);
        harness.run_steps(2);
        harness.get_by_label("A4");
        switch_to(&mut harness, WorkspaceTab::ResonatorSnail);
        rig.feed(&samples, rate);
        harness.run_steps(2);
        let chart = harness
            .get_by_role_and_label(Role::Image, "Resonator spiral")
            .rect();
        let note = harness.get_by_label("A4").rect();
        let settings = harness
            .get_by_role_and_label(Role::Button, "Snail settings")
            .rect();
        assert!((chart.center() - note.center()).length() <= 1.0);
        assert!(harness.query_by_label("Spread").is_none());
        let captures = std::env::var_os("FRETBOARD_SNAIL_SCREENSHOTS").map(std::path::PathBuf::from);
        let nav = harness.get_by_role_and_label(Role::Button, "Snail").rect();
        assert!(nav.top() >= 24.0);
        assert!(
            chart.width() >= 288.0 && chart.top() > nav.bottom() && settings.bottom() <= 592.0,
            "chart {chart:?}, settings {settings:?}"
        );
        if let Some(dir) = &captures {
            harness.render().unwrap().save(dir.join("320-snail.png")).unwrap();
        }

        tap_at(&mut harness, settings.center());
        harness.run_steps(2);
        assert!(
            harness
                .query_by_role_and_label(Role::Image, "Resonator spiral")
                .is_none()
        );
        let spread = harness.get_by_role_and_label(Role::Slider, "Spread").rect();
        assert!(spread.height() >= space::TOUCH_H);
        let nudge = harness.get_by_role_and_label(Role::Button, "+").rect();
        let before = harness.state().audio.analysis_settings().concert_pitch_hz.0;
        tap_at(&mut harness, nudge.center());
        harness.run_steps(2);
        assert_eq!(
            harness.state().audio.analysis_settings().concert_pitch_hz.0,
            before + 0.5
        );
        if let Some(dir) = &captures {
            harness
                .render()
                .unwrap()
                .save(dir.join("320-settings.png"))
                .unwrap();
        }

        let done = harness.get_by_role_and_label(Role::Button, "Done").rect();
        assert!(done.height() >= 48.0);
        tap_at(&mut harness, done.center());
        harness.run_steps(2);
        assert_eq!(
            harness
                .get_by_role_and_label(Role::Image, "Resonator spiral")
                .rect(),
            chart
        );
        harness.get_by_label("A4");
        switch_to(&mut harness, WorkspaceTab::Tuner);
        harness.get_by_label("A4");
    }

    /// Each split panel (`mobile_split`) with the node of its screen and one of its
    /// config's controls.
    const SPLITS: [(WorkspaceTab, &str, &str); 2] = [
        (WorkspaceTab::LiveAnalysis, "Spiral spectrogram", "FFT"),
        (WorkspaceTab::Staff, "Violin staff", "Treble"),
    ];

    /// All nodes labelled exactly `label`, as one rect (a slider and its caption share
    /// one name), or `None` if there are none.
    fn rect_of(harness: &Harness<'_, App>, label: &str) -> Option<Rect> {
        rects(harness)
            .into_iter()
            .filter(|(_, l, _)| l == label)
            .map(|(_, _, rect)| rect)
            .reduce(|a, b| a.union(b))
    }

    /// The phone's split panels (Stas, 2026-10-22: «экран инструмента сверху, его конфиг
    /// снизу, и только если конфиг включён»): the screen is whole on the first screen with
    /// the config under it in portrait and beside it, on the right, in landscape; with the
    /// config hidden its controls are gone and the screen keeps the room.
    #[test]
    fn split_panels_put_the_screen_over_its_config_and_take_the_room_without_it() {
        for size in PHONES {
            let portrait = size.y > size.x;
            for (tab, screen_label, config_label) in SPLITS {
                let at = format!("{} at {size:?}", tab.label());
                let shown = phone_with(size, app_with_rolls(tab));
                let pane = pane(&shown, size);
                let screen = rect_of(&shown, screen_label).unwrap();
                let config =
                    rect_of(&shown, config_label).unwrap_or_else(|| panic!("{at}: no {config_label}"));
                assert!(
                    pane.contains_rect(screen),
                    "{at}: screen {screen:?} is not whole in {pane:?}"
                );
                assert!(
                    pane.contains_rect(config),
                    "{at}: config {config:?} is not in {pane:?}"
                );
                // Nothing past the split's right edge (the picker row's: both span the
                // shell's content width), where each part's scroll area clips. The
                let edge = shown.get_by_role_and_label(Role::Button, "Panels").rect().right() + 0.5;
                let past: Vec<_> = rects(&shown)
                    .into_iter()
                    .filter(|(_, _, rect)| rect.right() > edge)
                    .collect();
                assert!(past.is_empty(), "{at}: past the split's right edge: {past:?}");
                if portrait {
                    assert!(
                        screen.bottom() < config.top(),
                        "{at}: screen {screen:?} over config {config:?}"
                    );
                } else {
                    assert!(
                        screen.right() < config.left(),
                        "{at}: screen {screen:?} left of config {config:?}"
                    );
                }

                let mut app = app_with_rolls(tab);
                app.mobile_config_shown = false;
                let hidden = phone_with(size, app);
                assert!(
                    rect_of(&hidden, config_label).is_none(),
                    "{at}: hidden config still shows"
                );
                let alone = rect_of(&hidden, screen_label).unwrap();
                assert!(
                    pane.contains_rect(alone),
                    "{at}: screen {alone:?} alone is not whole in {pane:?}"
                );
                assert!(
                    alone.height() >= screen.height(),
                    "{at}: {alone:?} shrank from {screen:?}"
                );
            }
        }
    }

    /// Frames for everything transient to die down before a screenshot is compared: the
    /// scroll bars egui shows while a pane scrolls fade out over about a second of the
    /// harness's 60 fps clock.
    const SETTLE: usize = 60;

    /// A finger's tap at `at`: down and up in place, as the phone sends it (no hover is
    /// left behind — kittest's `click` leaves its pointer, and a hover highlight, there).
    fn tap_at(harness: &mut Harness<'_, App>, at: eframe::egui::Pos2) {
        use crate::app::touch_fingers::{
            Finger,
            gesture,
        };
        gesture(harness, &[(Finger::FIRST, at, at)], 0);
    }

    fn mobile_tab_label(tab: WorkspaceTab) -> &'static str {
        MOBILE_SCREENS
            .iter()
            .find(|(screen, _)| *screen == tab)
            .map_or(tab.label(), |(_, label)| *label)
    }

    /// Go to `tab` the way a user does, via Panels for additional tools.
    fn switch_to(harness: &mut Harness<'_, App>, tab: WorkspaceTab) {
        if !MOBILE_SCREENS.iter().any(|(screen, _)| *screen == tab) {
            let at = harness
                .get_by_role_and_label(Role::Button, "Panels")
                .rect()
                .center();
            tap_at(harness, at);
            harness.run_steps(2);
        }
        let at = harness
            .get_by_role_and_label(Role::Button, mobile_tab_label(tab))
            .rect()
            .center();
        tap_at(harness, at);
        harness.run_steps(SETTLE);
        assert!(harness.state().mobile_panel == tab);
    }

    /// Scroll the panel's pane down, as far as it goes up to `by` dp.
    ///
    /// By wheel, not by a finger: a drag from the pane's middle lands on whatever control
    /// is there (a slider, the roll), and what is under test is the pane's offset, not how
    /// it got there — egui keeps it the same either way.
    fn scroll_pane(harness: &mut Harness<'_, App>, size: Vec2, by: f32) {
        use eframe::egui::{
            Event,
            Modifiers,
            MouseWheelSource,
            MouseWheelUnit,
            TouchPhase,
        };
        harness.event(Event::PointerMoved(pane(harness, size).center()));
        harness.event(Event::MouseWheel {
            unit:      MouseWheelUnit::Point,
            delta:     vec2(0.0, -by),
            modifiers: Modifiers::NONE,
            phase:     TouchPhase::Move,
            source:    MouseWheelSource::Unknown,
        });
        harness.run_steps(4);
        harness.event(Event::PointerGone);
        harness.run_steps(SETTLE);
    }

    /// Zoom the take roll in time with two fingers spread sideways on it, and check that
    /// it took — the state a phone user is most likely to set and lose.
    fn zoom_take_roll(harness: &mut Harness<'_, App>, size: Vec2) {
        use crate::app::touch_fingers::{
            Finger,
            gesture,
        };
        let roll = harness.get_by_role_and_label(Role::Image, "Take roll").rect();
        let on_screen = roll.intersect(pane(harness, size));
        assert!(
            on_screen.width() > 120.0 && on_screen.height() > 20.0,
            "at {size:?} the take roll {roll:?} is not on screen to pinch"
        );
        let unzoomed = harness.render().expect("wgpu render failed");
        let c = on_screen.center();
        gesture(
            harness,
            &[
                (Finger::FIRST, c - vec2(20.0, 0.0), c - vec2(55.0, 0.0)),
                (Finger::SECOND, c + vec2(20.0, 0.0), c + vec2(55.0, 0.0)),
            ],
            8,
        );
        harness.run_steps(SETTLE);
        assert!(
            harness.render().expect("wgpu render failed") != unzoomed,
            "at {size:?} the pinch did not zoom the take roll"
        );
    }

    /// Leaving a panel for another and coming back finds it exactly as it was left — pane
    /// scrolled, take roll zoomed — pixel for pixel, on every panel. Its state lives on
    /// `App` or under ids that do not depend on which panel the shell drew last; a panel
    /// that kept it in a layout-positional id, or reset it on being shown, would come back
    /// scrolled to the top or zoomed out.
    #[test]
    fn leaving_a_panel_and_coming_back_finds_it_as_it_was_left() {
        let size = PHONES[0];
        for tab in WorkspaceTab::ALL {
            let mut harness = phone_with(size, app_with_rolls(tab));
            scroll_pane(&mut harness, size, 150.0);
            if tab == WorkspaceTab::TakeRecorder {
                zoom_take_roll(&mut harness, size);
            }
            let left = harness.render().expect("wgpu render failed");

            let elsewhere = match tab {
                WorkspaceTab::Drone => WorkspaceTab::PitchRoll,
                _ => WorkspaceTab::Drone,
            };
            switch_to(&mut harness, elsewhere);
            switch_to(&mut harness, tab);
            assert!(
                harness.render().expect("wgpu render failed") == left,
                "{} is not as it was left after a visit to {}",
                tab.label(),
                elsewhere.label()
            );
        }
    }

    /// Turning the phone over and back (any resize — split screen, a fold) puts every panel
    /// back as it was: the take roll keeps its zoom, the split panels their config.
    ///
    /// Unscrolled on purpose: a scrolled pane keeps its offset only as far as the turned
    /// layout reaches, as egui clamps it there (the standing neck lies down a third as
    /// tall). Today the manifest locks the phone in portrait anyway — see the handoff.
    #[test]
    fn turning_the_phone_and_back_puts_every_panel_back() {
        let size = PHONES[0];
        for tab in WorkspaceTab::ALL {
            let mut harness = phone_with(size, app_with_rolls(tab));
            if tab == WorkspaceTab::TakeRecorder {
                zoom_take_roll(&mut harness, size);
            }
            harness.run_steps(SETTLE);
            let upright = harness.render().expect("wgpu render failed");

            harness.set_size(vec2(size.y, size.x));
            harness.run_steps(SETTLE);
            harness.set_size(size);
            harness.run_steps(SETTLE);
            assert!(
                harness.render().expect("wgpu render failed") == upright,
                "{} changed across a turn of the phone",
                tab.label()
            );
        }
    }

    /// A control's role: what a finger has to hit.
    fn is_control(role: Role) -> bool {
        matches!(
            role,
            Role::Button | Role::TextInput | Role::Slider | Role::CheckBox | Role::ComboBox
        )
    }

    /// REGRESSION: every control of every panel is a finger's height on a phone, portrait
    /// and landscape.
    ///
    /// Nine of the sixteen panels had targets under 44 dp: 28 dp pills (tonic, voice,
    /// clef, detector…), 31 dp Reset buttons, 20 dp checkboxes and every slider at 20 dp —
    /// the snail's "44 dp" knobs included, since egui's `Slider` wraps itself in a
    /// `horizontal` and `add_sized` never reached it. Now the row controls take the touch
    /// band from `segmented::row_band` and egui's own widgets from `theme::finger_sized`.
    #[test]
    fn every_control_is_a_finger_target_on_a_phone() {
        let mut failures = Vec::new();
        for size in PHONES {
            for tab in WorkspaceTab::ALL {
                let harness = phone_with(size, app_with_rolls(tab));
                let small: Vec<_> = rects(&harness)
                    .into_iter()
                    .filter(|(role, _, rect)| is_control(*role) && rect.height() < space::TOUCH_H)
                    .map(|(role, label, rect)| format!("{role:?} '{label}' {:.0} dp", rect.height()))
                    .collect();
                if !small.is_empty() {
                    failures.push(format!("{} at {size:?}: {small:?}", tab.label()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "under a finger's height:\n{}",
            failures.join("\n")
        );
    }

    /// REGRESSION: a slider or a combo never parts from its caption on a phone — the
    /// caption sits on the control's line, just left of it.
    ///
    /// Caption, slider and readout were three items of a wrapping row, and on 360–412 dp
    /// (the config cards, Scale Finder's mix, Monitor gain) or a landscape row (the
    /// fretboard's "Scale") the caption ended one line and its control opened the next.
    /// `SliderRow` and `PillCombo::caption` now place each pair as one item.
    #[test]
    fn captions_stay_on_the_line_of_their_control_on_a_phone() {
        let mut failures = Vec::new();
        for size in PHONES {
            for tab in WorkspaceTab::ALL {
                let harness = phone_with(size, app_with_rolls(tab));
                let nodes = rects(&harness);
                for (role, name, control) in &nodes {
                    if !matches!(role, Role::Slider | Role::ComboBox) {
                        continue;
                    }
                    // The caption: a label ending just left of the control, on its line —
                    // or heading the control's row from right above it, starting no
                    // further right (the snail's "Pitch A4" over its −/slider/+ row, one
                    // line of which would be wider than the screen). A caption left at the
                    // end of the line above starts right of a control that opens a line.
                    // A combo is named by its selection, a slider by its caption, so the
                    // pair is found by place, not by name.
                    let caption = nodes.iter().find(|(r, _, label)| {
                        let beside = label.right() <= control.left()
                            && control.left() - label.right() <= 12.0
                            && (label.center().y - control.center().y).abs() <= 1.0;
                        let heading = label.bottom() <= control.top()
                            && control.top() - label.bottom() <= 12.0
                            && label.left() <= control.left();
                        *r == Role::Label && (beside || heading)
                    });
                    if caption.is_none() {
                        failures.push(format!(
                            "{} at {size:?}: {role:?} '{name}' {control:?} has no caption beside it",
                            tab.label()
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// REGRESSION: the fretboard's seven note pills stay on one line, and their "Root"
    /// with them — beside the pills, or right above them where the pair is wider than the
    /// line — on a phone.
    ///
    /// Caption and pills were eight items of the tuning's wrapping row: on 360 dp "Root"
    /// was left at the end of the tuning's line with every pill on the next, on 412 dp
    /// "Root C" ended it and D…B went below. `wrap_row` moves them as one.
    #[test]
    fn the_root_pills_keep_with_their_caption_on_a_phone() {
        const NOTES: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
        for size in PHONES {
            let harness = phone(size, WorkspaceTab::FretboardControls);
            let root = harness.get_by_label("Root").rect();
            let first = harness.get_by_role_and_label(Role::Button, NOTES[0]).rect();
            let beside = (first.center().y - root.center().y).abs() <= 1.0
                && first.left() > root.right()
                && first.left() - root.right() <= 12.0;
            let heading = first.top() >= root.bottom()
                && first.top() - root.bottom() <= 12.0
                && (first.left() - root.left()).abs() <= 1.0;
            assert!(
                beside || heading,
                "at {size:?} the C pill {first:?} is neither beside nor under its caption {root:?}"
            );
            for note in NOTES {
                let pill = harness.get_by_role_and_label(Role::Button, note).rect();
                assert!(
                    (pill.center().y - first.center().y).abs() <= 1.0,
                    "at {size:?} the {note} pill {pill:?} left the line of C {first:?}"
                );
            }
        }
    }
}
