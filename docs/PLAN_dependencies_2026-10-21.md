# Fretboard: зависимости → code smells — 2026-10-21

Запрос Стаса: один fleet-трек, сначала 6 сессий на свежие зависимости,
включая egui и egui_dockyard, если используется, затем 8 на code smells.
Единая серия `fretboard-deps`, общая очередь из 14 областей и лимит
14 сессий, включая уже начатую первую. Рабочая ветка `main`.
Отдельная серия `fretboard-code-smell` остановлена, её очередь перенесена сюда.

## Очередь

Один назначенный пункт — область одной сессии. Незаконченный пункт передать
следующей сессии; не закрывать заранее и не запускать вложенные серии.

<!-- AUTORUN_TASKS_START -->
- [x] dependency-inventory — проверить все прямые, целевые, dev- и git-зависимости, доступные релизы и совместимость; снять исходные проверки и записать короткий список обновлений/осознанных исключений.
- [x] egui-upgrade — согласованно обновить eframe/egui, egui_tiles, egui_kittest и граф рендеринга до свежих совместимых версий, мигрировать используемые API, проверить desktop и UI-тесты.
- [x] audio-upgrade — обновить cpal, ringbuf, rustfft, realfft, resonators и остальные аудиозависимости; сохранить расчётные контракты, проверить затронутый DSP и нативное аудио.
- [x] platform-upgrade — обновить wasm-bindgen/js-sys/web-sys, Android/JNI и hot-reload зависимости, восстановить web/Android/desktop пути при изменении API.
- [x] remaining-dependencies — обновить остальные прямые и транзитивные зависимости и Cargo.lock; повторно проверить свежесть и отсутствие ненужных дублей egui; разобрать standalone probe с учётом его назначения.
- [x] upgrade-validation — проверить итоговый граф на desktop, wasm и Android, прогнать подходящие тесты и rustdoc; исправить регрессии, записать итоговые версии, реальные исключения и остаток.
- [x] smell-baseline — после завершения upgrade-validation выполнить MCP-аудиты, clippy и code_smell stats/каталог/применимые детекторы, собрать адресный backlog с приоритетами и известными FP.
- [x] domain-types — разобрать primitive obsession, голые индексы/единицы и половинчатые миграции; использовать существующие канонические типы и проводить тип через внутренние вызовы.
- [x] error-contracts — разобрать fallback-затычки, Option, NaN и внешние ошибки; исправить подтверждённые нарушения контрактов без подавления диагностики. Сессии 9 и 11: остаток s10 (take_marks/take_roll/PITCH_BENCH_LIMIT) исправлен, см. хендоф.
- [x] piano-roll-ui — сессия 12: снято и исправлено 5 дефектов, вопросы Стасу в хендофе. (Стас, 21.10.2026: «улучшить пианоролл») разобрать пианоролл как инструмент: `src/ui/pianoroll.rs`, `src/app/pitch_roll_panel.rs`, `src/app/take_roll.rs`. Сначала снять текущее поведение kittest-сценариями и скриншотами (масштаб/скролл по времени и высоте, подписи рядов, читаемость нот/вибрато, выделение и разметка, производительность длинного тейка), записать список конкретных неудобств с адресами, затем исправить самые ценные. Locked-решения violin_trainer_plan (стафф ≠ пианоролл, LABEL_MIN_ROW_H и т. п.) не ломать; спорные продуктовые развилки — в хендоф вопросом Стасу, не молча.
- [x] phone-ui — сессия 13: мобильная оболочка под kittest, 8 дефектов исправлено, вопросы Стасу в хендофе. (Стас, 21.10.2026: «улучшить UI для телефона») Android/узкий портрет: прогнать ключевые панели в kittest на ширинах 360–420 dp и в портрете/ландшафте, найти обрезания, мелкие touch-цели (<~44 dp), жесты, которые требуют мыши/hover, переполнение тулбаров и панелей egui_tiles. Учитывать `docs/android/GOTCHA_egui_layout_width_doubling.md`. Исправить подтверждённое, Android `--lib` сборка обязательна; живой прогон на телефоне — за Стасом, назвать отдельно.
- [x] deps-refresh — сессия 14: прямые — последние stable, в lockfile два транзитивных патча (memmap2, tokio), проверки в хендофе. Повторная сверка свежести прямых зависимостей с registry/upstream (резолвер `cargo update --dry-run`, свежие major); обновить то, что вышло после upgrade-validation, с проверкой desktop/wasm/Android. Нечего обновлять — закрыть одной строкой.
- [x] phone-pianoroll — сессия 15: роллы влезают в пейн, гуттер/поля ужаты по слову Стаса, тач-цели и пинч-разметка, вопросы в хендофе. (Стас, 22.10.2026: «пиано ролл посмотреть, сами экраны, их переключение», 5 сессий — пункты phone-*) пианороллы на телефоне: тейк-ролл, живой ролл, pitch roll (`src/ui/pianoroll.rs`, `src/app/pitch_roll_panel.rs`, `src/app/take_roll.rs`). Снять kittest-сценариями и скриншотами на 360/412 dp в портрете и ландшафте: читаемость рядов и подписей, масштаб и скролл ПАЛЬЦЕМ (пинч, пан по времени и высоте; shift+wheel и ховер на телефоне не существуют — у каждой такой ручки нужен тач-эквивалент), разметка тапом, touch-цели ≥44 dp, фиксированная высота 360 px живого ролла на узком экране. Исправить подтверждённое; вопросы s12 (ховер-readout, правка меток, пауза живого ролла) — если ответ нужен для телефона, предложить вариант в хендоф вопросом, не решать молча.
- [x] <a id="phone-split-layout"></a>phone-split-layout — сессия 16: общая раскладка `app/mobile_split.rs` у снейла, Pitch Roll, Live analysis и Violin Staff; переключателя конфига у панелей нет — вопрос в хендофе. **Решение Стаса 22.10.2026, не пересматривать:** на телефоне экран инструмента СВЕРХУ, его конфиг СНИЗУ, и только если конфиг включён (выключен — экран на всю высоту). Касается снейла, пианоролла и детектора нот; сделать ОДНОЙ стандартной раскладкой «экран делится на два» (общий виджет/функция мобильной оболочки, а не три копии), остальные панели с парой «вид + настройки» перевести на неё же, где пара есть. Найти, как сейчас устроены снейл/пианоролл/детектор на узком экране и где у них конфиг; переключатель «показать конфиг» — существующий, если он есть у панели, иначе вопрос в хендоф. Пропорция деления и поведение в ландшафте (рядом, как у грифа по ориентации) — предложить с kittest-снимками 360/412 dp; kittest-сценарий: конфиг вкл/выкл меняет высоту экрана, ничего не обрезано.
- [x] phone-screens-inventory — сессия 17: таблица 16 экранов в хендофе, общие шапка карточки/текст графика/подписи рядов исправлены, остаток — в phone-screens-fix. Перепись ВСЕХ экранов/панелей на телефоне: как до каждого добраться (сколько тапов), что на нём, kittest-снимок каждого на 360/412 dp портрет+ландшафт. Таблица экран → путь → дефекты с адресами в хендоф; исправить дешёвое, остальное — следующим пунктам.
- [x] phone-screen-switching — сессия 18: «назад» Android (пикер → прошлая панель → свернуть, не во время записи), настройки на Android наконец сохраняются, переключение/поворот сохраняют панели попиксельно; вопросы в хендофе. Переключение экранов: выбор панели (вопрос s13 №1 — сейчас «все видны после одного тапа»), кнопка/жест «назад» Android, сохранение состояния при переключении и повороте (скролл, зум ролла, выделение, позиция грифа), переключение при идущей записи/воспроизведении/дроне (звук не рвётся, запись не теряется). kittest-сценарии на каждый переход; дефекты — фикс.
- [x] phone-screens-fix — сессия 19: все контролы 16 панелей ≥44 dp на 4 размерах (было ниже на 9 панелях), общий `ui::slider_row::SliderRow` и подпись+комбо неразрывны, вход на Android больше не сбрасывается на дефолтный; s13 №3 решён «по месту» с замером, см. хендоф. Остаток дефектов из phone-screens-inventory и phone-screen-switching по убыванию пользы; вопрос s13 №3 (мобильный `interact_size` глобально или по месту) — предложить с замером, сколько экранов задевает.
- [x] phone-validation — сессия 20: обход 16 панелей × 4 размера, исправлены отрыв «Root», висящие `|` (`ui::wrap_row`) и десктопные поля 9 карточек на телефоне; release-APK собран; устройства в adb не было — живой прогон за Стасом. Повторный kittest-обход всех экранов и переходов на тех же ширинах, Android `--lib` и сборка APK; живой прогон на устройстве — только если `adb devices -l` показывает устройство и соседние серии (wlphone, openlinks) его сейчас не держат (спросить их по имени через SendMessage), иначе назвать «за Стасом». Итог: что исправлено, что осталось, вопросы.
- [x] reuse-and-boundaries — сессии 21–22: схема id входов и поиск по списку — один `audio::input_route` (iter-chain 2 группы → 0; кнопка «System» без системного входа больше не включает микрофон); «струна+лад → нота» — `Tuning::fretted`, лады целей тюнера/резонатора привязаны к `VISIBLE_FRETS`, хит-тест ховера — от `NOTE_PILL`; `Scale::notes` без пересчёта. Повторный прогон и разбор FP — в backlog ниже. Разобрать дубли, feature envy, длинные цепочки, data/arg clumps и циклы модулей; колокализовать инварианты, переиспользуя существующее.
- [x] audio-code-smells — сессия 23: четвёрка `(shared, settings, input_gain, input_level)` → `core::PipelineLinks`, обёртки `push_samples`→`push_samples_at` схлопнуты; audio-тред сворачивает подряд идущие команды входа в одну пересборку (восстановление открывало устройство до 3 раз); `sqrt_warp` — одна копия с предусловием `>= 0` вместо мёртвого `max(0.0)`; выбор f32-выхода дрона и тест-ноты — один `output::synth_output`. Свежий Dylint nan-clamp: domain 4 → 2 (оба — полы под log, FP). Разбор — в backlog ниже. Разобрать подтверждённые smells native/wasm capture, workers, replay и DSP; сохранить аудиочасы, численные алгоритмы и realtime-свойства.
- [x] ui-code-smells — сессия 24: инвариант метки `start < end` — в `NoteMark::spanning` (строка файла меток больше не обходит конструктор; нулевая метка отсеивается там же); ролл получает ширину через `Gutters::roll_width` — пейн уже гуттеров давал вывернутый plot, а драг при нулевой ширине писал NaN в окно тейка (kittest). Разбор — в backlog ниже. Разобрать применимые egui-детекторы, состояние панелей, диапазоны и ввод; сохранить поведение, проверить изменённую интеракцию egui_kittest.
- [x] remaining-findings — сессия 25: unsafe hot-patch в `main.rs` получил SAFETY (доверие к `dx serve`, ребазировка по `aslr_reference`, `for_pid` — только маршрут), отказ dlopen больше не убивает поток hot reload молча; устаревший `allow(too_many_arguments)` у `draw_right_scale` (7 аргументов) снят, остальные 4 `allow` → `expect` с причиной и cfg (wasm/not(test)). Dead-pub/Debug — без правок, разбор в backlog. Исправить оставшиеся приоритетные подтверждённые находки baseline, проверить policy-check и устаревшие allowlist при наличии политики; не изобретать работу ради счётчика.
- [x] smell-validation — сессия 26: все принятые движки повторены (MCP, clippy, syntax, Dylint, RA на чистой копии — exit 0, кроме неприменимого half-migration); единственный новый firm — repack-flow `AudioEngine`/`AudioContext` держали четвёрку врозь и пересобирали `PipelineLinks` (полумиграция s23) — теперь одно поле `links`. Дельта, FP и остаток — в backlog ниже. Повторить применимые детекторы с сопоставимым охватом, проверить изменения на desktop/wasm/Android, зафиксировать дельту, FP и конкретный оставшийся backlog.
- [x] Ноябрьское обновление после s26 — сессия 27: ringbuf 0.6.0 (major, код без правок), wasm-bindgen-набор, realfft, ron и 81 транзитивный пакет; ahash удержан на 0.8.12 — вопрос Стасу в разделе «Ноябрьское обновление (сессия 27)». Сверить прямые зависимости основного приложения и lifecycle probe с registry и закреплёнными форками, применить доступные обновления. Проверить desktop, wasm и Android по разделу «Границы и проверки», записать причину каждого оставшегося пина.
- [x] Сессия 28: Clippy all-targets 0 (было 2), wasm 0 предупреждений (было 12) — декодер тейка вынесен в `melody/take_decode.rs` под cfg потребителей; детекторы — только syntax-слой и arg-clump, остальные Dylint не запустились (exit 2), см. раздел «Проверка после fboffline (сессия 28)». Проверить изменившийся после s26 код по Clippy, применимым детекторам и тестам UI. Исправить подтверждённые находки и повторить затронутые проверки. Сверить состояние параллельной серии fboffline и выбрать свободные участки, сохраняя её изменения и решения по DSP. Найдено s27 (не тронуто, файлы fboffline): clippy `unnecessary_lazy_evaluations` ×2 в тестах `src/audio/dsp/pitch_bench.rs:327,962`; на wasm 12 предупреждений dead-code — `melody.rs` (`TapeDecode`, `decode_tape*`, `tape_index_at`, `CENTRED_*`, поля `frame`/`frontend`) и `trellis.rs:333 decode_phrase`: офлайн-декодер не используется в wasm-сборке, нужен cfg или потребитель — решение за fboffline.
<!-- AUTORUN_TASKS_END -->

Очередь строго последовательная: smell не начинать до завершения всех шести
областей обновления, включая upgrade-validation. Лимит сессий не заменяет
проверку завершения: если обновление требует продолжения, следующий ход
продолжает его, а smell остаётся в очереди.

## Границы и проверки

Перед правками прочитать AGENTS/CLAUDE, проектные дополнения, относящиеся
документы и `memory/module_layout_and_target_gates.md`. Обновлять зависимости
по фактическим релизам registry/upstream на момент работы. Начальная версия
eframe — 0.36.2; egui 0.37.0 опубликован:
[релизы egui](https://github.com/emilk/egui/releases).
В корневом Cargo.toml используется egui_tiles; egui_dockyard не объявлен.
Проверить весь граф: если dockyard отсутствует, не добавлять новый docking
движок ради обновления. Если обнаружится — обновить существующую зависимость.
Не переносить в fretboard вендор и форки bur.

Обновления major разрешены вместе с необходимой миграцией API. Для связки
egui выбирать совместимый граф, причину удержанного пакета записывать явно.
Не менять алгоритмы детектора, продуктовый UI и форматы данных попутно.
Не ослаблять тесты и численные эталоны. `resonators` намеренно следует ветке
`onepole-bank`: учитывать комментарий манифеста, не заменять форк старым crates.io.
`probes/lifecycle_probe` — самостоятельный воспроизводимый upstream-репро:
прочитать его README и оценить, допустимо ли обновление закреплённых версий;
если разрушает исходное измерение — оставить с причиной, без переписывания истории.

Итоговый охват:
- desktop: `cargo clippy --all-targets`, подходящие lib/integration/UI-тесты;
- wasm: `cargo check --target wasm32-unknown-unknown --lib --bins`;
- Android: `cargo check --target aarch64-linux-android --lib` с доступным NDK;
- rustdoc: `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --lib`, цели по затронутым API.

Wasm `--all-targets` не является гейтом: dev-dep egui_kittest/wgpu нативный.
Проверки выбирать по изменению; полный проход — после интеграции.
Называть реально выполненные цели/тесты. Недоступный SDK — ограничение проверки,
а не доказательство зелёной сборки. Рабочее окно Стаса не перезапускать.
Коммитить только свои пути, не пушить, чужую `.claude/` не включать.

## Code smells

Предыдущий рефактор Ф1–Ф7 в `docs/refactor_plan.md` завершён: не повторять.
Прочитать локальный skill code-smell и README установленного инструмента.
Порядок: scoped MCP health/audit → clippy → code_smell, первой командой
суиты — `stats`. Проверять фактический каталог, включая egui и доступные
compiler/semantic движки. Exit 2, отсутствие политики и unresolved —
ограничения проверки, а не pass. До семантического поиска использовать MCP.
Настраивать политику только по реальным доменам проекта, с объяснением
исключений; не добавлять произвольные allowlist ради чистого отчёта.

Исходный вывод сохранить вне git в состоянии единой серии; итог оценивать
по дельте и фактическому охвату. Кандидатов подтверждать чтением контрактов,
FP объяснять (trait signatures, численные clamps, domain bundles и т.д.).
Полезные находки исправлять, не ограничиваясь отчётом и не изобретая работу
ради счётчика. Единый backlog и текущий хендоф — раздел ниже.

Сохранять locked-решения `docs/note_detection.md` §7 и памяти проекта.
Не менять DSP-поведение, численные эталоны, продуктовые решения или старые
форматы ради smell. H3/H7 и снос ремонтного слоя ждут Стаса;
новые настройки и переключатели не добавлять. Для изменённой UI-интеракции
использовать существующий egui_kittest, state-тест не заменяет проверку ввода.
Форматировать только изменённые файлы. Вложенные серии и субагенты не нужны.
Находки вне скоупа записывать в backlog с адресом и причиной.

## Инвентаризация зависимостей — 2026-10-21

Проверены оба манифеста и lockfile, workspace/target/dev-разделы: в приложении
27 прямых имён (26 registry и один git), build-dependencies нет; в standalone
probe три registry-зависимости. Исходный корневой lockfile содержит 503 пакета.
`cargo metadata --locked` и `cargo tree --locked --target all --duplicates`
подтвердили единственный egui 0.36.2 и отсутствие dockyard/другой docking-библиотеки.
Свежесть проверена через live crates.io API для каждого прямого имени;
ниже текущие **locked** версии и последние стабильные релизы, не только требования
манифеста. Корневые Cargo.toml/Cargo.lock в этой сессии не обновлялись.

| Область | Зависимости: исходная → доступная версия |
|---|---|
| egui-upgrade | [eframe](https://crates.io/api/v1/crates/eframe), egui, egui_kittest и связка epaint/egui-wgpu/egui-winit/egui_glow: 0.36.2 → 0.37.0; [egui_tiles](https://crates.io/api/v1/crates/egui_tiles): 0.17.1 → 0.18.0 |
| audio-upgrade | [ringbuf](https://crates.io/api/v1/crates/ringbuf): 0.5.2 → 0.5.3 |
| platform-upgrade | [wasm-bindgen](https://crates.io/api/v1/crates/wasm-bindgen): 0.2.128 → 0.2.129; wasm-bindgen-futures: 0.4.78 → 0.4.79; js-sys/web-sys: 0.3.105 → 0.3.106 |
| remaining-dependencies | [serde_json](https://crates.io/api/v1/crates/serde_json): 1.0.151 → 1.0.154; обновить совместимые транзитивные версии в Cargo.lock |

Остальные 17 registry-зависимостей уже на последних стабильных версиях:

| Назначение | Locked = последний stable |
|---|---|
| Общие | itertools 0.15.0, nom 8.0.0, serde 1.0.229, web-time 1.1.0 |
| DSP/native | rustfft 6.4.1, realfft 3.5.0, cpal 0.18.2, hound 3.5.1 |
| Dev | ron 0.12.2, image 0.25.10 |
| Desktop hot reload | subsecond 0.7.10, dioxus-cli-config 0.7.10, tungstenite 0.30.0 |
| Android | android-activity 0.6.1, jni 0.22.4, ndk-context 0.1.1 |
| Wasm wire format | postcard 1.1.3 |

Совместимость и осознанные исключения:

- В собственной временной копии манифеста и lockfile реально выполнен
  `cargo update -p eframe -p egui_tiles -p egui_kittest`: набор 0.37.0/0.18.0
  разрешается с одним egui. Затем полный `cargo update` нашёл ещё 43 обновляемых
  пакета; это проверка разрешения, API приложения с новыми версиями ещё не собирался.
  wgpu 30.0.1 и winit 0.30.13 остаются последними стабильными и совместимыми;
  принудительно переводить winit на 0.31.0-beta.3 не нужно.
  MSRV новой egui-связки 1.95, установлен rustc 1.101.0-nightly (2026-10-04).
- [eframe 0.37](https://github.com/emilk/egui/blob/0.37.0/crates/eframe/CHANGELOG.md)
  перестал безусловно включать `egui-winit/clipboard`: при наших
  `default-features = false` добавить desktop feature `clipboard`, сохраняя
  копирование/вставку. Этот вариант графа тоже успешно разрешён в scratch.
  `default_fonts` уже включён явно. Для миграции проверить
  `src/app/workspace.rs` (Behavior/Panel), `src/ui/theme.rs` (fonts) и
  `tests/pill_layout.rs`: в kittest 0.37 строже проверяются glyph/accessibility,
  появился `with_context_setup`. Тесты и пиксельные ожидания не ослаблять.
- wasm-bindgen-семейство обновлять вместе: js-sys 0.3.106 и futures 0.4.79
  требуют **=0.2.129**, web-sys требует **=0.3.106** js-sys. Новый eframe
  допускает этот набор. realfft 3.5.0 требует rustfft ^6.4.0 и сохраняет
  единственный num-complex 0.4.6. Android activity/cpal сходятся на jni 0.22.4.
- [resonators PR #6](https://github.com/jhartquist/resonators/pull/6) открыт,
  не merged. Ветка onepole-bank и Cargo.lock совпадают на `67152aa9`;
  crates.io всё ещё 0.1.1, upstream HEAD уже объявляет неопубликованную 0.1.2.
  Сохранить наш fork/ветку и lock: опубликованная версия не заменяет OnePoleBank
  и f64 phase fix. На момент проверки нового коммита ветки для обновления нет.
- subsecond/dioxus-cli-config 0.8.0-alpha.3 — prerelease; оставить согласованную
  стабильную пару 0.7.10. Транзитивные дубли вроде itertools 0.14 через rav1e,
  jni-sys 0.3/0.4 через ndk и платформенные objc2 не устранять прямыми пинами.
- lifecycle_probe сохранить с обоими исходными Cargo-файлами: все три прямые
  версии уже последние, а обновление остальных пакетов изменит окружение
  измерения android-activity#174. В README добавлены роль lockfile и проверенная
  locked-команда; `cargo-apk apk run --help` не предлагает флаг `--locked`.

Вспомогательные инструменты тоже просмотрены: npm-манифеста нет, CJS используют
Node builtins и сохранённый aubio WASM; Python имеет PEP 723-зависимости, JVM —
явные версии в `tools/tuner_app_probe.py`. Последние stable проверены через
[PyPI JSON](https://pypi.org/pypi/swift-f0/json) и
[Maven metadata](https://repo.maven.apache.org/maven2/org/jetbrains/kotlin/kotlin-stdlib/maven-metadata.xml):

- SwiftF0 0.1.2 → 0.3.0 сознательно **не обновлять** в oracle/lag probe:
  это другой внешний эталон. Сохранить также pinned pitch-benchmark commit,
  Tuner commit и aubio WASM; пересоздание численных эталонов не входит в серию.
- Для незакреплённых Python support-пакетов доступны numpy 2.5.4, pandas 3.0.6,
  scipy 1.18.1, torch 2.14.1, torchaudio 2.11.0, torchcodec 0.17.0,
  soundfile 0.14.0, librosa 1.0.0, numba 0.68.0, tqdm 4.70.1,
  onnx 1.23.2, onnxruntime 1.31.0, matplotlib 3.11.2.
  `uv lock --script <script> --python 3.12 --no-python-downloads --dry-run --no-build`
  успешно разрешил swiftf0_oracle (83 пакета), lag_sweep_probe (76) и
  pitch_roll_plot (18), учитывая весь заявленный Python-диапазон.
  Wheels не устанавливались, runtime/ABI и пересчёт корпусов не проверялись.
- JVM reference harness удержать: Kotlin/compiler/stdlib 2.4.10 (доступен 2.4.21),
  kotlin-reflect 1.6.10 (2.4.21), coroutines 1.8.0 (1.11.0), annotations 13.0
  (26.1.0). Это инструменты воспроизведения сохранённого Tuner, не runtime
  fretboard; обновлять их вместе с внешним эталоном отдельной предметной задачей.

Исходные проверки, все на старом графе, все cargo-команды с `--locked`:

- `cargo clippy --all-targets` — pass с одним существующим warning
  `chunks_exact_to_as_chunks` в `src/audio/dsp/sieve.rs:907` (lib test).
- `cargo test --all-targets` — 242 lib + 2 UI passed, 0 failed, 36 ignored;
  пять bin harness собраны, в них 0 тестов. Ignored/корпусные замеры не запускались.
- `cargo check --target wasm32-unknown-unknown --lib --bins` — pass.
- `cargo check --target aarch64-linux-android --lib` — pass с NDK r27c,
  `ANDROID_NDK_ROOT`, `CC_aarch64_linux_android` (clang API 26) и
  `AR_aarch64_linux_android` (llvm-ar). Та же команда с
  `--manifest-path probes/lifecycle_probe/Cargo.toml` — pass.
- `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --lib` — pass.
  APK/браузер/физическое аудио не запускались; итоговые проверки нового графа
  по-прежнему обязательны в upgrade-validation.

## Итог обновлений (сессия 6)

Сессия 6: upgrade-validation завершён, все шесть областей обновления закрыты;
блокеров и выявленных регрессий нет. Исходники и lockfile в этой сессии
не потребовали изменений. На 2026-10-21 повторно проверены live
[crates.io API](https://crates.io/api/v1/crates/eframe) всех 26 прямых
registry-зависимостей (три имени standalone probe входят в этот набор),
а также egui, wgpu и winit. Все прямые registry-зависимости приложения —
последние stable. Итоговые locked-версии:

| Область | Версии |
|---|---|
| UI/рендеринг | eframe/egui/egui_kittest 0.37.0, egui_tiles 0.18.0, wgpu 30.0.1, winit 0.30.13 |
| DSP/native | rustfft 6.4.1, realfft 3.5.0, cpal 0.18.2, ringbuf 0.5.3, hound 3.5.1 |
| Общие | itertools 0.15.0, nom 8.0.0, serde 1.0.229, serde_json 1.0.154, web-time 1.1.0 |
| Desktop hot reload | subsecond/dioxus-cli-config 0.7.10, tungstenite 0.30.0 |
| Android | android-activity 0.6.1, jni 0.22.4, ndk-context 0.1.1 |
| Wasm | wasm-bindgen 0.2.129, wasm-bindgen-futures 0.4.79, js-sys/web-sys 0.3.106, postcard 1.1.3 |
| Остальные dev | ron 0.12.2, image 0.25.10 |

`cargo metadata --locked`, `cargo tree --locked --target all --duplicates`
и обратное дерево egui подтвердили 502 пакета, единственный egui 0.37.0
и согласованный UI-граф; dockyard отсутствует. Повторный
`cargo update --dry-run --verbose` с обновлением registry/git — 0 изменений.

Реальные исключения:

- resonators 0.1.1 — намеренный fork onepole-bank с OnePoleBank/f64 phase fix;
  `git ls-remote` вновь подтвердил locked HEAD `67152aa9`. Crates.io не заменяет fork.
- subsecond/dioxus-cli-config 0.8.0-alpha.3 и winit 0.31.0-beta.3 — prerelease;
  сохраняются последние stable из таблицы.
- 118 транзитивных записей ниже latest stable разобраны в сессии 5 по registry
  index и resolved-рёбрам: несовместимые major исключены требованиями родителей.
  Например, eframe/egui_glow/wgpu удерживают glow ^0.17; epaint — harfrust ^0.12,
  skrifa ^0.44, vello_cpu ^0.2; accesskit/atspi — zbus ^5; cpal — alsa ^0.11.
  Дубли image/rav1e, proc-macro и платформенных цепочек требуют миграции upstream;
  прямых пинов или дополнительных форков ради их удаления нет.
- lifecycle_probe сохраняет оба исходных Cargo-файла и окружение MIUI-замера
  android-activity#174; его три прямые версии уже последние stable.
- Внешние численные эталоны, SwiftF0 0.1.2 и JVM/reference harness сохранены
  по причинам из инвентаризации; их обновление подменило бы исходное измерение.

Реально выполнено на окончательном графе (cargo с `--locked`):

- `cargo test --all-targets` — 244 lib + 2 UI passed, 0 failed, 36 ignored;
  пять bin harness собраны, в них 0 тестов. Включены egui_kittest pixel-тесты,
  RON round-trip и чтение layout tiles 0.17.1. Численные эталоны не изменялись;
  ignored/корпусные замеры не запускались.
- `cargo clippy --all-targets` — pass с прежним warning
  `chunks_exact_to_as_chunks` в `src/audio/dsp/sieve.rs:907`.
- `cargo build --bin fretboard-app` — pass.
- `cargo check --target wasm32-unknown-unknown --lib --bins` — pass.
- `cargo check --target aarch64-linux-android --lib` — pass для приложения
  и отдельно `--manifest-path probes/lifecycle_probe/Cargo.toml`;
  NDK r27c, CC clang API 26, AR llvm-ar. Probe lockfile не изменился.
- `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --lib` — pass для desktop,
  с `--target wasm32-unknown-unknown` и с `--target aarch64-linux-android`.
- Trunk 0.21.14 `build --locked --public-url /upgrade-s6/` — pass для
  fretboard-app и dsp_worker, wasm-bindgen CLI 0.2.129. Как и в сессии 4,
  использован `env -u NO_COLOR` из-за внешнего `NO_COLOR=1`.
- Отдельный headless Chromium: sub-path, canvas и один DSP worker загрузились;
  Ready получен, на Init(48000) и 4096 синтетических сэмплов пришёл Snapshot
  8204 байта. JS-исключений, worker errors и ошибок загрузки бандла нет.
  Микрофон/getDisplayMedia, физическое аудио, APK/устройство и применение
  hot-reload patch этим проходом не проверялись; окно Стаса не запускалось.
- `git diff --check` — pass.

Остатка по обновлениям нет. Smell-аудит в сессии 6 не начинался.

## Ноябрьское обновление (сессия 27)

Сверка 2026-11-29 (`cargo update --dry-run --verbose`, `cargo info`, `git ls-remote` форка),
toolchain — nightly 1.102.0 (2026-11-22). Применено:

| Область | Было → стало |
|---|---|
| Native audio | ringbuf 0.5.3 → **0.6.0** (major) |
| DSP | realfft 3.5.0 → 3.5.1 |
| Wasm | wasm-bindgen 0.2.129 → 0.2.130, wasm-bindgen-futures 0.4.79 → 0.4.80, js-sys/web-sys 0.3.106 → 0.3.107, postcard 1.1.3 → 1.2.0 |
| Dev | ron 0.12.2 → 0.12.3 |
| Транзитивные | 81 пакет, в т. ч. wgpu/naga 30.0.1 → 30.0.2, accesskit 0.25.1 → 0.25.2; exr больше не тянет pulp/raw-cpuid (взамен multiversion) |

ringbuf 0.6.0: ломающая часть — внутренние трейты (`Raw` вместо unsafe-методов в
`Producer`/`Consumer`/`RingBuffer`, удалены deprecated frozen-обёртки, появились `try_new` и
`CapacityError`). Наш срез API (`HeapRb::new`, `Split::split`, `try_push`, `try_pop`, `pop_iter`,
`occupied_len`) собрался без правок; `SharedRb` и `Caching` сверены диффом исходников 0.5.3/0.6.0 —
порядок публикации индексов тот же, так что realtime-путь захвата не изменился.

Оставшиеся пины и их причины:

- **ahash 0.8.12 (доступен 0.8.15) — удержан в `Cargo.lock`, манифест не трогает.** 0.8.14/0.8.15
  переписали хеш-функцию, а `egui::Id` — это хеш ahash с фиксированным сидом: с новой версией
  меняются все id. `persist::tests::workspace_layout_from_egui_tiles_0_17_1_still_loads` падает
  (в фикстуре записан id дерева `17911279808499307576`), а у пользователя после обновления один раз
  пропала бы сохранённая память egui (скролл, свёрнутые секции, состояние под id) — она лежит в
  хранилище под старыми хешами. Сама раскладка тайлов загрузилась бы: дерево несёт свой id с собой.
  Пин держит только lockfile: следующий `cargo update` снова поднимет ahash, и этот тест упадёт —
  тогда `cargo update -p ahash --precise 0.8.12`.
  **Вопрос Стасу:** принять ahash 0.8.15 ценой разового сброса памяти egui (тогда тест раскладки
  сравнивать без id дерева или снять новую фикстуру) или держать 0.8.12 до следующего релиза egui?
- resonators — форк `onepole-bank`, HEAD по-прежнему `67152aa9`, PR #6 не влит, crates.io 0.1.1.
- subsecond/dioxus-cli-config 0.7.10 — выше только 0.8.0-alpha.4; winit 0.30.13 — выше только
  0.31.0-beta.4 (и его версию задаёт eframe).
- eframe/egui/egui_kittest 0.37.0, egui_tiles 0.18.0, cpal 0.18.2, android-activity 0.6.1 и
  остальные прямые — последние stable, не пины.
- lifecycle_probe — манифест и lockfile не тронуты: три прямые версии (android-activity 0.6.1,
  jni 0.22, ndk-context 0.1) последние, а 17 доступных транзитивных патчей изменили бы окружение
  замера android-activity#174.

Попутно: три headless-теста (`ui::theme::tests::ui_symbols_have_a_glyph`, оба `ui::plot_text::tests`)
падали и на старом lockfile — epaint в debug паникует на `TexturesDelta`, брошенной с неприменённой
дельтой (атлас шрифта); тесты теперь явно очищают её, проверки не изменены. Почему они проходили
в s26, не выяснено (с тех пор сменился только nightly).

Второй попутный отказ — флак пиксельных `workspace::tests::{leaving_a_panel…, turning_the_phone…}`
(«Controls is not as it was left after a visit to Drone», примерно 1 из 3 полных прогонов при load
average 33+): Controls раз в 2 с настенных часов перечитывает список входов, а тестовый движок
`AudioEngine::without_device` отдавал реальные устройства машины — кнопки источника включались
посреди теста. Теперь движок без audio-треда входов не предлагает (`available_inputs`, тест
`an_engine_without_a_device_offers_no_inputs`); четыре полных прогона lib подряд зелёные.

Проверено на итоговом графе: `cargo clippy --all-targets` (2 предупреждения — тесты fboffline, см.
следующий пункт очереди); `cargo test --all-targets` — lib 320 passed, 0 failed, 37 ignored, UI-тесты
и bin-harness зелёные; `cargo check --target wasm32-unknown-unknown --lib --bins`;
`cargo check --target aarch64-linux-android --lib` (NDK r27c) и то же `--locked` для lifecycle_probe;
`RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --lib`. APK, браузер и живое аудио не запускались.

## Проверка после fboffline (сессия 28)

Серия fboffline остановлена (О1–О3 закрыты, О0 и О4 ждут Стаса), её файлы свободны; DSP-решения
и эталоны не тронуты — правки ниже не меняют ни одного расчёта.

- **Clippy** `--all-targets`: 2 → 0 (`then(|| …)` → `then_some` в тестах `pitch_bench.rs`).
- **Wasm dead-code**: 12 → 0. Декодер тейка (`tape_index_at`, `TapeDecode`, `decode_tape*`,
  константы `CENTRED_*`) перенесён без изменений из `melody.rs` в `src/audio/dsp/melody/take_decode.rs`;
  модуль и `PitchTrellis::decode_phrase` собираются под `cfg(any(test, not(wasm32)))` — это гейт
  их единственных потребителей (`audio::test_rig`, `audio::wav_diagnostic`). Запись ленты
  (`TapeFrame`, `MelodyTape`) осталась в `melody` — её пишет общий `audio::core`; два поля,
  которые на wasm только пишутся, помечены `expect(dead_code)` с причиной. Когда О4 даст
  wasm-потребителя, оба cfg снять (записано в О4 плана офлайн-пересчёта).
- **Rustdoc** `-D warnings` падал на ссылке `Self::without_device` (`native/imp.rs:400`, метод
  только под `cfg(test)`) — ссылка заменена текстом.
- **Детекторы** (`stats`: 105 файлов, 1475 fn, 181 struct, 0 parse ERROR). Выполнены syntax-слой
  (prim, range-sub, range-order, god-file, dep-cycle, option-crutch, naive-time, test-no-assert,
  nan-swallow, nan-clamp, scan-loop) и compiler arg-clump. В изменённых файлах новых подтверждённых
  находок нет: option-crutch `segmenter.rs:173` (`position(..).unwrap_or(len)`) и
  `take_decode.rs:160` (`dt` первого кадра фразы) — законное «до конца»/номинал, не затычка;
  arg-clump `MelodyTape`/`Reanalysis` — рыхлая пара без общего инварианта; god-file size-only 8
  (как в s26); mute-тесты 2 — старые пробы-распечатки.
  **Не выполнены** (exit 2, это не pass): iter-chain, feature-envy, scan-rank, range-flow и
  compiler-варианты nan-clamp/nan-swallow/scan-loop/range-order — установленный бинарь
  `code_smell` (сборка 22.11) ждёт Dylint-библиотеки под nightly-2026-07-23, а чекаут
  инструмента уже перевёл их на nightly-2026-11-14 и сейчас правится другой сессией; нужен
  `install.sh` после того, как там закончат. Гиперграф MCP не пересобирался: `unsafe_audit` — 1
  (тот же `main.rs`), в изменённом коде нет unsafe, каналов и статиков.
- P3 без правки: `segment_tape` требует строго возрастающих времён ленты (один тейк); лента с
  перезапуском часов уронит `Duration::from_secs_f64` на отрицательном интервале. Сейчас
  единственный вызов — `Rig::reanalyse` по одному тейку; предусловие стоит проверить при О4.
- Проверено: `cargo clippy --all-targets`; `cargo test --lib` — 320 passed, 0 failed, 37 ignored
  (включая kittest-тесты панелей); wasm `--lib --bins`; Android `--lib`; rustdoc lib. APK, браузер
  и живое аудио не запускались.

## Текущее состояние — хендоф сессии 20 (Claude)

**phone-validation закрыт — телефонная серия phone-* завершена.** Следующая область —
`reuse-and-boundaries` (smell). Блокеров нет. Живой прогон на устройстве — **за Стасом**:
`adb devices -l` в начале и в конце сессии пуст, поэтому соседей (wlphone, openlinks) не
спрашивал.

Обход: kittest+wgpu-стенд снял все 16 панелей × 360×740/412×915/740×360/915×412,
постранично с прокруткой, плюс раскрытый пикер (110 кадров; просмотрены, стенд и PNG
удалены). Переходы, поворот, «назад», тач-цели, подписи и наложения покрывают существующие
`workspace::tests`, `mobile_back::tests`, `mobile_split::tests` — все зелёные.

Исправлено в s20:
- **«Root» отрывался от своих нот** (Fretboard Controls): на 360 dp подпись висела одна в
  конце строки строя, все семь пилюль — ниже; на 412 dp «Root C» в конце, D…B ниже. Теперь
  подпись и пилюли — одна группа, пилюли — неделимая подгруппа: на 412+ рядом с «Root», на 360
  — под ней, все семь в ряд (промежуток пилюль на таче 6 dp вместо 10: при 10 ряд 316 dp, а
  карточка 314). Тест `workspace::tests::the_root_pills_keep_with_their_caption_on_a_phone`
  (падал до правки на 360 и 412).
- **Разделители `|` в конце перенесённой строки** (Controls «System |», FFT1 «16.4k |»,
  General «6.1k |», Range «C8 |», счётчики грифа): общий `ui::wrap_row` — `keep_together`
  (группа как одна позиция переносимого ряда; ширину помнит с прошлого кадра, первый кадр
  отбрасывается `request_discard`) и `separated` (разделитель рисуется, только если группа
  осталась на его строке). Применён во всех `ui.separator()` переносимых рядов: Controls,
  Fretboard Controls, Config General/FFT1/Resonator FFT, счётчики грифа, узкая шапка тейк-ролла.
  Тесты `ui::wrap_row::tests` (группа целиком на новую строку без разделителя; широкая группа
  переносится внутри, не за край).
- **Поля карточек на телефоне**: 9 карточек (Controls, Fretboard Controls, Drone, Config ×3,
  Input Scope, Bank, Waterfall, Scale Finder, гриф) держали десктопные 14–16 dp, а роллы,
  снейл, стан, тейк — 6 dp (s15, «марджины меньше»). Все переведены на `theme::card_pad`;
  десктоп без изменений. На 360 dp это +16–20 dp ширины рядам.
- Подсказка дрона на таче — «Tap keys…» вместо «Click keys…».

Остаток (не дефект или вопрос, не делалось):
- Гриф в ландшафте: лады выше 12-го теснее пилюль, имена налезают (известно с s13); манифест
  держит портрет (вопрос s18 №2).
- Live analysis в ландшафте 740×360 — спираль ≈150 dp (пол s16); Violin Staff в портрете —
  пусто под станом (вопрос s19 №1); Scale Finder «· have 0.0s» отдельной строкой под Window
  на 360 dp.
- Строки корпуса Take Recorder (▶ дубля) на таче — по-прежнему не проверены: стенд без корпуса.
- Живьём за Стасом: «назад» (s18), сохранение настроек и входа на Android (s18/s19),
  пинч ролла, запись в фоне.

APK: `cargo apk build --lib --release` (NDK r27c) — собран и подписан debug-ключом,
`target/release/apk/fretboard.apk` 5,9 МБ, свежий `.so` с кодом s18–s20 внутри (проверено
по строкам). Установка: `adb install -r target/release/apk/fretboard.apk`.

Проверки s20 (`--locked`): `cargo clippy --all-targets` и `--target aarch64-linux-android
--lib` (NDK 27.0.12077973, API 26) — чисто; `cargo test --release --lib --test pill_layout`
— 294 lib + 2 UI passed, 36 ignored; wasm `--lib --bins`; rustdoc lib `-D warnings` desktop
и Android (private items); `git diff --check` — pass.

Вопросы Стасу — все прежние в силе: s13 №1, s15 №1–3, s16 №1–3, s18 №1–3, s19 №1. Новых нет.

### Хендоф сессии 19, история

**phone-screens-fix закрыт.**
Вопросы s13 №1, s15 №1–3, s16 №1–3, s18 №1–3 в силе; s13 №3 закрыт замером (ниже), новый — №1.

Исправлено:
- **Тач-цели.** Замер kittest (16 панелей × 360×740/412×915/740×360/915×412, роли
  Button/Slider/CheckBox/ComboBox/TextInput): до — цели ниже 44 dp на 9 панелях, 36 из 64
  сочетаний, на 360×740 76 штук (Resonator FFT 18, Drone 16, Controls 10, Snail 8, Fretboard
  Controls 7, Scale Finder 6, General/FFT1 по 4, Violin Staff 3). Все слайдеры были 20 dp,
  включая «44 dp» ручки снейла: egui `Slider` сам заворачивается в `ui.horizontal`, и
  `add_sized([w, 44])` его не достаёт — высоту даёт только `interact_size.y`. После — 0.
- **s13 №3 решён «по месту», через канонические виджеты, не глобальным `interact_size`**:
  `segmented::row_band` (28 под мышью, 44 на таче) — высота пилюли, `RowCaption`,
  `PillCombo` и строк его попапа; `theme::finger_sized` — скоуп для родных виджетов egui
  (чекбокс Δφ, Reset, слайдер). Глобальный `interact_size.y = 44` поднял бы и каждый
  `ui.horizontal` с текстом и шапки карточек (это пол высоты ряда), а пилюли (фикс. 28) не
  достал бы вовсе. Цена на 360×740 — рост страницы: Resonator FFT +218 dp, Drone +150,
  Controls +123, General/FFT1 +73, Fretboard Controls +48, конфиг снейла +24; остальные 0.
  Десктоп не меняется, кроме мелочи: подписи Volume/Brightness/Mic gain/A4 pitch — теперь
  `RowCaption` (14 px, как у соседей), элементы ряда центрованы по полосе.
- **Неделимый ряд «подпись + слайдер + значение»** — `ui::slider_row::SliderRow` вместо
  `drone_panel::slider_row`, тела `resonator_panel::mobile_slider`, 17 inline-копий в
  `controls.rs` и 2 в `scale_finder/controls.rs`. Один rect фиксированной ширины (wrapped-ряд
  переносит его целиком), слайдер ужимается только на строке уже него, ширина значения —
  по концам диапазона (или образцу, «C#0» у Range), так что драг не переносит ряд.
- **Подпись + комбо** — `PillCombo::caption`: Device, Tuning, Scale (в ландшафте «Scale»
  висел в конце ряда), Window, FFT, Key стана (ручной расчёт `KEY_GROUP_W` убран).
- Дрон: Play 36 → 44 dp, клавиши целой октавы (ландшафт) 27 → 44 dp. Scale Finder:
  «· have 0.0s» рвалось посреди и ложилось на слайдер окна — неразрывно.
- Конфиг split-панели, длиннее своей доли, теперь со сплошной полосой скролла (плавающая
  egui видна только под наведённым указателем).
- **Вход на Android**: re-kick по разрешению звал `set_selected_input_id(None)` — на КАЖДОМ
  запуске сохранённый вход менялся на дефолтный. Теперь `AudioEngine::reopen_input`
  (команда `ReopenInput`): аудио-тред помнит последний запрос `SwitchInput` и переоткрывает
  его. Живьём не проверено (за Стасом).

Тесты (`app::workspace::tests`): `every_control_is_a_finger_target_on_a_phone` (все
панели × 4 размера; заменил проверку двух роллов) и
`captions_stay_on_the_line_of_their_control_on_a_phone` (у каждого слайдера/комбо подпись
рядом на его линии или над рядом; мутант со «Scale» отдельной подписью ловится на
412×915). Снимки Controls/Drone/Config*/Scale Finder/Snail/Staff/Fretboard Controls
просмотрены (стенд и PNG удалены).

Для `phone-validation` (замечено, не делалось):
- Разделители `ui.separator()` в wrapped-рядах на узком экране висят в конце строки
  (Controls «System |», FFT1 «16.4k |», Range «C8 |») — косметика.
- Ручка слайдера на таче — капсула ≈35 dp (egui: радиус = высота/2.5); под палец удобно,
  выглядит крупно.
- Без изменений: спираль Live analysis в ландшафте ≈150 dp, верхние лады грифа в ландшафте,
  тело Scale Finder ≥420 dp, строки корпуса Take Recorder на таче, запись в фоне — тишина.

Проверки s19 (`--locked`): `cargo clippy --all-targets` и `--target aarch64-linux-android
--lib` — чисто; `cargo test --release --lib` — 290 passed, 36 ignored; `--test pill_layout`
— 2 passed; wasm `--lib --bins`; rustdoc lib `-D warnings` desktop и Android (private items);
`git diff --check` — pass. APK и живой телефон — пункт phone-validation.

Вопрос Стасу (s19):
1. Violin Staff в портрете: стан упирается в 260 dp (шаг линий ≤20), под ним до конфига
   ~450 dp пусто (412×915). Разрешить стану на телефоне расти (крупнее ноты, меньше нот по
   ширине) или оставить?

### Хендоф сессии 18, история

**phone-screen-switching закрыт.**

Исправлено:
- **Кнопка/жест «назад» не делали ничего** — даже не сворачивали пикер: winit отвечает
  Android «обработано» на любую клавишу, кроме громкости, и система назад не выполняет, а
  приложение `Key::BrowserBack` не читало. Теперь `app/mobile_back.rs`: раскрытый пикер →
  свернуть; иначе прошлая панель (стек `App::mobile_back_stack`: каждая панель один раз,
  повторный выбор поднимает её наверх, не персистится); стек пуст → свернуть приложение
  (`android_perm::move_task_to_back`, JNI `Activity.moveTaskToBack(true)` — как системный
  «назад» на первом экране Android 12+, не `finish()`). Повторы зажатой клавиши не считаются.
  **Пока пишется дубль, «назад» на первом экране приложение не сворачивает**: в фоне Android 9+
  отдаёт захвату тишину, дубль писался бы тишиной, а свайп от края на жестовой навигации —
  частая случайность (вопрос 1).
- **На Android не сохранялось ничего** — ни выбор панели (s17 писала «персистится» — на
  телефоне это было неправдой), ни строй/лад/анализ/дрон: `eframe::storage_dir` для Android
  `None`. `android_main` теперь даёт `persistence_path` = `internal_data_path()/app.ron`;
  eframe сохраняет на каждом suspend. Живьём не проверено (за Стасом).
- Попутно: clippy Android-цели (раньше гоняли только `check`) — `is_multiple_of` в heartbeat.

Проверено, дефектов нет (kittest, 360×740): у всех 16 панелей «прокрутил (и у Take Recorder
зум тейк-ролла пинчем) → другая панель → назад» даёт **попиксельно тот же кадр**
(`workspace::tests::leaving_a_panel_and_coming_back_finds_it_as_it_was_left`; мутант с id
скролла, зависящим от навигации, ловится); поворот в ландшафт и обратно — тоже попиксельно, без
прокрутки (`turning_the_phone_and_back_puts_every_panel_back`). Прокрученная страница при
повороте теряет смещение ровно там, где повёрнутая раскладка короче (гриф: лежачий втрое ниже
стоячего) — кламп egui, не трогал. Звук при переключении: каждая команда движку — только по
действию юзера, дубли и кадры реплея собираются в `App::ui` вне панелей, запись/дрон/реплей
живут в аудио-треде — переключение панелей их не касается (по коду; движок стенда без
устройства). Тесты «назад»: `mobile_back::tests` (пикер, обход стека и выход, удержание, дубль).

Для `phone-screens-fix`/`phone-validation`:
- (Сделано в s19: `reopen_input`.) Сохранённый вход (`selected_input_id`) на Android теперь грузится, но первый кадр каждого
  запуска перебивает его: re-kick по разрешению зовёт `set_selected_input_id(None)`
  (`workspace.rs`, android `render`). Нужен re-kick с запрошенным id (у движка гонка: id
  известен только после успешного открытия).
- Уход в фон по Home во время записи пишет тишину (было и до s18) — foreground service или
  стоп записи на suspend; решение за Стасом, если это сценарий.
- APK не собирался; живой прогон «назад»/персиста — пункт phone-validation.

Проверки s18 (`--locked`): `cargo clippy --all-targets` и `cargo clippy --target
aarch64-linux-android --lib` (NDK 27.0.12077973, API 26) — чисто; `cargo test --release --lib
--test pill_layout` — 288 lib + 2 UI passed, 36 ignored; wasm `--lib --bins`, rustdoc lib
`-D warnings` desktop и Android (private items), `git diff --check` — pass.

Вопросы Стасу (s18):
1. «Назад»: пикер → прошлая панель → свернуть приложение; во время записи на первом экране —
   остаётся. Так?
2. Манифест держит телефон в портрете (`Cargo.toml`, `orientation = "portrait"`), а s13–s17
   делали ландшафтные раскладки (они работают в kittest). Разрешить поворот (`sensor`)?
3. Живой ролл и стан кормятся только пока на экране (движок держит 2 с): ушёл на дрон на 5 с
   — в ролле дыра, ноты стана пропали. Кормить всегда из `App::ui`, как дубли?

### Хендоф сессии 17, история

Путь к экрану: каждая из 16 панелей — **2 тапа** (строка «панель ▼» → плитка), текущая —
0; выбор персистится (`App::mobile_panel`; на Android — только с s18), по умолчанию Resonator Snail. Плитки 44 dp,
на 360 dp две колонки (8 рядов). Снято kittest+wgpu: 16 панелей × 360×740/412×915/
740×360/915×412 и шапки на 1280×800 (стенд и PNG удалены).

Исправлено в s17 (общими помощниками, не по месту):
- Шапка карточки «заголовок + подзаголовок + бейдж»: бейдж ставился right-to-left после
  колонки заголовка, колонка на телефоне брала всю ширину — «waiting for input» /
  «0 samples» лежал поверх подзаголовка, а у Scale Finder шапка распирала карточку за
  правый край экрана (обрезались бейдж и тело). Теперь `app::card_header`: бейдж первым,
  подзаголовок переносится левее него — Input Scope, Resonator Bank/Waterfall, Scale
  Finder, Violin Staff. Попутно бейджи больше не тянутся в высокую «каплю» (десктоп тоже:
  «—» стана, «waiting for input» у Bank/Waterfall/Scale Finder).
- Текст внутри графиков — `ui::plot_text`: подпись справа от заголовка рисуется, только если
  влезает (Input Scope «Raw waveform preview», Bank, обе спирали — у спиралей это заменило
  мобильные заглушки `subtitle = ""`); подсказка пустого графика переносится по его ширине
  (Bank, Waterfall, Scale Finder, водопад тюнера, Input Scope; `snail::draw_hint` переехал
  сюда). На 360 dp они обрезались с обеих сторон.
- Подписи рядов Config General/FFT1/Resonator FFT и Scale Finder рвались посреди слова
  («Note | spread», «16 | ms») и наезжали на соседей → канонический `RowCaption`
  (неразрывный, по полосе пилюли); счётчики грифа переносятся целиком.

Тесты: `workspace::tests::no_text_is_laid_over_another_on_a_phone` — все панели × 4 размера,
ни одна надпись не лежит на другой надписи/контроле (мутант со старой шапкой ловится на
Bank/Waterfall/Scale Finder); `ui::plot_text::tests` — подпись не залезает на заголовок,
длинная подсказка в пределах графика.

| Экран | Что на нём | Остаток дефектов (адрес) |
|---|---|---|
| Resonator Snail (split) | спираль; конфиг — 8 ручек | слайдеры/Δφ 20 dp (`resonator_panel::draw_mobile_snail_settings`); конфиг длиннее 40% скроллится без индикатора |
| Pitch Roll (split) | живой ролл; конфиг spectrum/SWIPE′ | — |
| Live analysis (split) | статус, уровень, спираль; конфиг Tuner/FFT/Spiral | в ландшафте 740×360 спираль ≈150 dp (пол s16) |
| Violin Staff (split) | живая нота, стан; конфиг Clef/Key | портрет: стан ≤260 dp, ниже пусто до конфига (`staff_panel.rs:255`); пилюли Clef 28 dp |
| Take Recorder | имя+Record, корпус, тейк-ролл, разметка | строки корпуса (▶) на таче не проверены — стенд без корпуса |
| Fretboard | счётчики, вертикальный гриф | ландшафт: верхние лады теснее пилюли (как было, s13) |
| Fretboard Controls | строй, тоника C–B, лад | пилюли нот 28 dp; в ландшафте «Scale» в конце ряда, комбо на следующем; пара к Fretboard не на split (s16) |
| Controls | источник, устройство, гейн, монитор, A4, знаки | пилюли 28 dp, слайдеры 20 dp; «Monitor gain» отрывается от слайдера (`controls.rs`) |
| Config General / FFT1 / Resonator FFT | ручки анализа | на 360–412 подпись в конце строки, её слайдер — на следующей (ряд «подпись+слайдер+значение» не неделим, см. backlog s13 про общий виджет); слайдеры 20 dp, пилюли 28, Reset 31, Δφ 20 |
| Scale Finder | Method mix, окно, тело 420 dp | то же разделение подписи и слайдера в Method mix; тело ≥420 dp → в ландшафте скролл |
| Input Scope | статус, уровень, осциллограмма | — |
| Resonator Bank / Waterfall | водопад банка | — |
| Drone | Play, голос, режим, ноты, клавиатура | Play 36 dp, пилюли 28 dp; клавиши 27 dp в ландшафте (44 в портрете) |

Для `phone-screens-fix`: (1) неделимый ряд «подпись + слайдер + значение» — один общий
виджет вместо `drone_panel::slider_row`, `resonator_panel::mobile_slider` и ~15 inline в
`controls.rs`/`scale_finder/controls.rs` (+ тот же ряд даёт 44 dp цели); (2) вопрос s13 №3
(`interact_size` глобально/по месту): по переписи цели ниже 44 dp — на 9 панелях из 16 (все,
кроме Pitch Roll, Take Recorder, Live analysis, Input Scope, Bank, Waterfall, Fretboard).

Проверки s17 (`--locked`): `cargo clippy --all-targets` — чисто; `cargo test --release
--lib --test pill_layout` — 282 lib + 2 UI passed, 36 ignored; wasm `--lib --bins`,
Android `--lib` (NDK 27.0.12077973, API 26), rustdoc lib `-D warnings`, `git diff --check`
— pass. Живой телефон — за Стасом.

### Хендоф сессии 16, история

**phone-split-layout закрыт.**

Сделано: одна раскладка «экран сверху, конфиг снизу» — `app/mobile_split.rs`
(`split_screen` + `WorkspaceTab::splits_on_phone` + диспетчер `draw_mobile_part`).
Панель вступает, отдав две части; мобильная оболочка (`render_mobile_shell`) зовёт
split вместо общего скролла. Сейчас в ней:
- Resonator Snail — экран: карточка со спиралью; конфиг: прежняя полоса ручек
  (раньше ручки лежали в той же карточке под/рядом со спиралью);
- Pitch Roll — экран: заголовок + ролл на всю высоту экрана; конфиг: spectrum/SWIPE′;
- Live analysis — экран: статус, уровень входа, график; конфиг: Tuner/FFT/Spiral
  (на десктопе они в шапке карточки — там без изменений);
- Violin Staff — экран: живая нота + стан; конфиг: Clef/Key.

Раскладка: портрет — конфиг снизу по размеру содержимого, но не выше 40% пейна
(дальше скроллится сам); ландшафт — колонкой справа, не шире 45% (самый широкий ряд —
A4 снейла ≈294 dp, при 40% «Hz» уезжал за край). Размер конфига — прошлого кадра из
temp-памяти egui. Карточки экрана и конфига тянутся до стыка (без пустой полосы).
Конфиг скрыт → экран на весь пейн. Флаг `App::mobile_config_shown` (не персистится,
по умолчанию показан: ни одна ручка не пропала) — ручки у него нет, см. вопрос 1.
Попутно: подсказки в спирали («Play a sustained note…») переносятся по ширине графика
(`snail::draw_hint`) — в маленькой спирали ландшафта обрезались с обеих сторон; пол
телефонной спирали 240 → 150 (в 740×360 спираль снейла/Live analysis вылезала за низ).

Kittest: `mobile_split::tests` — геометрия split на настоящем Ui (конфиг вкл/выкл
меняет высоту/ширину экрана ровно на карточку конфига); `workspace::tests::split_panels_…`
на 360×740/412×915/740×360/915×412 — экран целиком на первом экране, конфиг под ним
(портрет) или справа (ландшафт), ничего за правым краем (ловит возврат 40% в ландшафте —
проверено мутантом), без конфига его ручек нет, ролл вырастает на высоту конфига.
Снимки всех 4 панелей × 4 размера × конфиг вкл/выкл просмотрены (стенд удалён).

Проверки s16 (`--locked`): `cargo clippy --all-targets` — чисто; `cargo test --release
--lib --test pill_layout` — 279 lib + 2 UI passed, 36 ignored; wasm `--lib --bins`,
Android `--lib` (NDK 27.0.12077973, API 26), rustdoc lib `-D warnings` (desktop и
Android с private items), `git diff --check` — pass. Живой телефон — за Стасом.

Для `phone-screens-inventory` (замечено, не делалось):
- Ещё пары «вид + настройки», не переведённые на split: Fretboard ↔ Fretboard Controls
  (на телефоне — две разные панели), Scale Finder (контролы над телом; у тела пол 420 dp
  и две колонки), Take Recorder (запись, корпус, ролл, разметка — не чистая пара).
- Violin Staff в портрете: стан ограничен 260 dp (шаг линий ≤20), ниже до конфига пусто.
- Конфиг длиннее своей доли (ручки снейла) скроллится внутри, признак — обрезанный ряд;
  отдельного индикатора скролла нет.
- Из s15: строки корпуса (▶ дубля) на таче не проверены — в стенде корпус пуст.

Вопросы Стасу (s16):
1. Переключатель «показать конфиг»: у панелей своего нет. Предлагаю один ⚙ справа в
   строке выбора панели (общий для всех split-панелей, персистится). Делать так?
2. «Детектор нот» понят как Live analysis (тюнер) и Violin Staff. Если имелся в виду
   другой экран (Take Recorder?), назови — переведу.
3. Пропорции: конфиг ≤40% высоты в портрете, ≤45% ширины справа в ландшафте; живой
   ролл теперь на всю высоту экрана (в портрете 412×915 ≈ 690 dp, раньше ≤360). Ок?

### Хендоф сессии 15, история

**phone-pianoroll закрыт.**

Сигнал «телефон» для общих с десктопом панелей — `ui::theme::is_touch_screen`
(`ctx.os()`: eframe ставит Android на устройстве; kittest-стенд телефона —
`Harness::builder().with_os(Android)`, через `set_os` в `context_setup` не
работает — kittest перетирает). Рядом `min_target_h` (44 dp на таче, 0 = родной
размер на десктопе) и `card_pad` (поля карточки). Десктоп этими правками не
меняется. Касания в kittest — `app/touch_fingers.rs` (Touch + эмуляция мыши первым
пальцем, как `egui-winit::on_touch`).

Исправлено (kittest-тесты в `app/workspace.rs`, `app/take_roll.rs`,
`ui/pianoroll.rs`; тесты высоты проверены мутантом):
- **Стас, 22.10: «экономнее, правый гуттер убрать, на левом минимум + названия
  нот, марджины меньше».** `pianoroll::Gutters`: на телефоне правой шкалы-метра
  нет, левый гуттер 30 px (самое широкое имя MIDI «D#-1» ≈26.5 px + 3; тест меряет
  все 128 нот шрифтами приложения), поля карточек ролла 6 dp вместо 14/16. Плот
  на 360 dp: 224 → 284 px. Десктоп — прежние 46+44.
- Живой ролл: фиксированные 360 px не помещались в ландшафт (пейн ≈270 px).
  Теперь `roll_height`: на таче ≤ видимого пейна − 2×44 dp, пол 160, потолок
  прежний. Тест: живой ролл целиком на первом экране на 360/412 dp портрет+ландшафт.
- Тейк-ролл (320 px, сам забирает драг) в ландшафте перекрывал весь пейн —
  страницу нельзя было ни докрутить, ни открутить обратно. Тест настоящими
  касаниями докручивает до ролла целиком и требует ≥44 dp свободного пейна.
- В шапке живого ролла spectrum/SWIPE′ наезжали на подсказку на узком экране —
  теперь своим рядом под ней (как у тейк-ролла).
- Тач-цели ≥44 dp: переключатели слоёв обоих роллов, Played, Undo last, Record и
  имя дубля. Тест обходит все Button/TextInput обеих панелей.
- Пинч с неподвижным «якорным» пальцем при взведённой разметке ставил метку
  (отпускание = клик egui). Нажатие с двумя пальцами больше не тап. Пинч в
  сторону = время, вверх-вниз = высота (классификация egui) — тесты касаниями;
  сам пан/зум пинча и раньше был верным (мутант показал), не трогал.
- Escape (сброс начатой метки) на телефоне недоступен → кнопка «Drop start»
  только на таче; подсказки называют tap/pinch/double-tap вместо click/wheel.

Проверки s15 (`--locked`): `cargo clippy --all-targets` — чисто; `cargo test
--release --lib --test pill_layout` — 273 lib + 2 UI passed, 36 ignored; wasm
`--lib --bins`, Android `--lib` (NDK 27.0.12077973, API 26), rustdoc lib
`-D warnings`, `git diff --check` — pass. Живой телефон — за Стасом.

Для `phone-split-layout`: `roll_height` меряет `clip_rect` пейна, поэтому «экран
сверху» должен давать ролл в собственной области (ScrollArea/clip) — тогда высота
подстроится сама. Кандидаты в «конфиг» у роллов: spectrum/SWIPE′ (+ line/no line у
тейк-ролла); строка Played/Undo — рабочая часть разметки, не конфиг.
Для `phone-screens-inventory`: строки корпуса (▶ дубля) на таче не проверены —
в стенде корпус пуст.

Вопросы Стасу (s15):
1. Узкий гуттер без правой шкалы — только телефон. Делать так же на десктопе?
2. Ховер-readout (s12 №1) на телефоне невозможен; тач-вариант — долгое нажатие на
   ролле показывает время/ноту под пальцем. Нужен?
3. Пауза живого ролла (s12 №3) на телефоне — тап по живому роллу = заморозка?

### Хендоф сессии 14, история

s14, 22.10.2026: все 26 прямых registry-зависимостей, egui/wgpu/winit — по
crates.io API последние stable (subsecond/dioxus-cli-config 0.8.0-alpha.3,
winit 0.31.0-beta.3 — по-прежнему prerelease). resonators: HEAD `onepole-bank`
= locked `67152aa9`. `cargo update` дал только патчи: memmap2 0.9.11→0.9.12
(Wayland через smithay-client-toolkit, только desktop) и tokio 1.54.0→1.54.1
(в графах desktop/wasm/Android не участвует). Lockfile lifecycle_probe не
тронут: README закрепляет окружение замера (у пробы были бы только
toml_*/unicode-ident). Проверено `--locked`: `cargo build --bin fretboard-app`,
`cargo clippy --all-targets` (чисто), `cargo test --release --lib --test
pill_layout` — 264 lib + 2 UI passed, 36 ignored; wasm `--lib --bins` и
Android `--lib` (NDK r27c, API 26) — pass.

### Хендоф сессии 13, история

**phone-ui закрыт.** Следующая область — `deps-refresh`, затем smell-области
по очереди. Блокеров нет.

Мобильная оболочка теперь собирается и под `cfg(test)`: `App::render_mobile_shell`
(всё, что рисует Android после JNI-разрешения), `App::for_ui_test` и
`AudioEngine::without_device` (без audio-треда, микрофон не открывается).
Снято 16 панелей × 360×740/392×850/412×915/740×360/850×392 dp (стенд и PNG удалены).

Исправлено (тесты в `app/workspace.rs`, каждый проверен мутантом):
- Лента 16 вкладок `horizontal_wrapped` занимала 6–8 строк (≈460 dp из 740,
  ≈230 из 360 в ландшафте). Теперь одна строка «панель ▼» 44 dp; тап раскрывает
  все панели плитками 44 dp, выбор сворачивает (состояние — temp-память egui).
- Снейл (панель по умолчанию) на 360×740 и в любом ландшафте был целиком под
  нижним краем без скролла (комментарий обещал несуществующий scroll). Спираль
  теперь первой, ручки под ней; в ландшафте (по ориентации экрана) — рядом.
  Ручки 44 dp, −/+ камертона 44×44 (были ≈18×26), подписи по центру ряда,
  «Pitch A4» — подпись своей строкой (значение уезжало за край).
- Мобильные панели в `ScrollArea::vertical` молча резали правый край. Теперь
  `both`, и ряды перенесены: имя дубля уступает Record, клавиатура дрона по
  пол-октавы 44 dp на узком, Mode/Pattern/Notes дрона, Clef+Key стана (Key
  с комбо переносится вместе), монитор и комбо устройства в Controls, счётчики
  грифа, подсказка Played, переключатели Take Roll (r-t-l ряд наезжал на подпись).
  Карточки с `set_min_width(w − 32)` были на 2 dp шире пейна (обводка) — `− 34`.
- **Регрессия egui 0.37** (upgrade её не заметил): эмодзи-шрифты ушли под
  фичу `monochrome_emoji_fonts`, ▶/■ на Play/Stop дрона и корпуса стали «тофу»;
  ●, ′ (SWIPE′), → не рисовались и раньше. Hack (уже в egui) добавлен последним
  fallback'ом Proportional; ✓/✗ (нет ни в одном шрифте) → √/×. Тест `ui::theme`.
- Слайдеры без доступного имени (Controls, Config*, Scale Finder, дрон, снейл)
  названы через `labelled_by`; `SegmentedButton`/`RowCaption`/спираль получили
  `widget_info` — TalkBack, и kittest-проверка доступности теперь проходит.

Проверки s13: `cargo test --release --lib --test pill_layout` — 261 lib + 2 UI
passed, 36 ignored; `cargo clippy --all-targets` чисто; wasm `--lib --bins`,
Android `--lib` (NDK r27c, API 26), rustdoc `-D warnings` desktop/Android/wasm,
`git diff --check` — pass. Живой прогон на телефоне и APK — за Стасом.

Вопросы Стасу (продуктовые, не делались):
1. Выбор панели раньше намеренно был «все видны сразу, не дропдаун»; теперь
   все видны сразу после одного тапа. Устраивает, или вернуть постоянную ленту?
2. ~~Гриф на телефоне~~ — Стас 22.10: «рисовать вертикально или скроллить по
   позициям». Сделан вертикальный (все 18 ладов без листания): карточка уже
   600 dp ставит гриф стоймя — порожек сверху, 1-я струна справа, номера ладов
   слева, скобки позиций справа плотнее. `Fretboard` говорит в координатах
   along/across (`NeckAxis`), рисовалки берут точки/линии из модели. Тест:
   ни одна пара пилюль нот не перекрывается на карточках 314/366 dp для всех
   трёх строёв (до — 7 dp между верхними ладами); kittest — гриф стоит на
   портрете и лежит в ландшафте. Ландшафт/десктоп не менялись: там верхние
   лады по-прежнему теснее пилюли (с ~7-го лада на 600 dp) — как было.
3. Десктопные панели (Controls/Config) на телефоне: слайдеры 18 dp, пилюли
   28 dp, чекбоксы — ниже 44 dp. Поднять мобильный `interact_size` глобально
   (всё станет выше и длиннее) или только по месту?

Попутно в backlog reuse-and-boundaries: ряд «подпись + слайдер + значение»
повторён в `drone_panel::slider_row`, `resonator_panel::mobile_slider` и ~15
раз inline в `controls.rs` — кандидат на общий виджет.

### Хендоф сессии 12, история

Снято поведение: временный kittest/wgpu-стенд рендерил синтетический 35 с тейк
(вибрато, трель, слип, гамма; тепло с партиалами) целиком, при зуме по времени
(1 с) и высоте (2–4 полутона, вся банка), в режиме разметки во время проигрывания
и на ширине 340 px; плюс kittest-драги. Стенд и PNG удалены. Отрисовка 35 с
тейка с 481-бинным теплом — 1–2 мс CPU (release) на кадр: оптимизировать нечего.

Исправлено (все с тестами, каждый проверен на мутанте — без фикса падает):
- `ui/pianoroll.rs` плейхед рисовался хвостом линии мелодии ⇒ пропадал в режиме
  разметки (линия выключена) и над паузой — ровно когда нужно видеть, докуда
  дошёл тейк. Теперь свой слой `draw_playhead`. Тест render.
- Подписи линейки времени рисовались **под** теплом и пропадали там, где звучало
  в нижних рядах. Линии остались под теплом, подписи — поверх (`time_ticks` один
  список для обоих). Тест render.
- Колонки cull-запаса тейк-ролла (±0.1 с за окном) рисовались в оба гуттера
  поверх имён нот (на окне 1 с — шире гуттера). Слои тепла/линии клипуются по plot.
- Правая «живая» шкала брала колонку за правым краем окна и мапила её бины сеткой
  банка, игнорируя `RollColumn::grid` ⇒ на слое SWIPE′ подсвечивала не те ноты.
  Общий `heat_grid`/`note_energy` для тепла и шкалы; нота вне сетки = 0, а не
  энергия крайнего бина. Литерал `9.0` → `LABEL_MIN_ROW_H`. Тест render.
- `app/take_roll.rs` горизонтальный драг с дрожанием в 1 px переводил высоту в
  `PitchFraming::Manual` ⇒ авто-кадрирование, показывающее слип, молча
  выключалось. Порог `PITCH_PAN_SLOP_PX` = 12 px (≈ ряд); kittest-драг 160 px
  с дрожанием 4 px. В подсказке теперь shift+wheel = высота.

Проверки s12: `cargo test --release --lib --test pill_layout` — 257 lib + 2 UI
passed, 36 ignored; `cargo clippy --all-targets` без предупреждений; wasm
`--lib --bins`, Android `--lib` (NDK 27.0.12077973, API 26), rustdoc lib
`-D warnings`, `git diff --check` — pass. Живое окно не запускалось.

Вопросы Стасу (продуктовые, не делались):
1. Ховер-readout времени/ноты под курсором в тейк-ролле — для точной разметки
   начала ноты сейчас есть только линейка.
2. Разметка: удаляется только последняя метка («Undo last»); нужно ли удаление/
   правка произвольной метки и подпись имени на баре?
3. Живой ролл: пауза/заморозка, высота 360 px фиксирована, интеракции нет.
4. При полном отзуме 35 с тейка слабые партиалы ярче на ~7% (перекрытие ячеек
   из-за +0.6 px против швов); лечится max-pool колонок на пиксель — делать ли.

### Хендоф сессии 11, история

Сессия 11 (error-contracts) исправила оба остатка s9:
- `take_marks::load_marks` → `Result`: только `NotFound` = «разметки ещё нет»,
  прочая ошибка открытия и сбой чтения строки (I/O, не-UTF-8) — `Err` с путём
  и номером строки; пропуск malformed JSON-строк сохранён.
- `take_roll`: `save_error: Option<String>` заменён на `MarksFile`
  (`InSync`/`WriteFailed`/`Unreadable`). Нечитаемый при открытии файл
  блокирует запись до переоткрытия тейка, статус «marks file unreadable,
  not overwritten: …»; прежнее «marks NOT saved: …» сохранено.
- `pitch_bench` `PITCH_BENCH_LIMIT`: unset = без лимита, неразбираемое
  значение — panic с именем и значением, как у соседних `PITCH_BENCH_*`.

Проверки s11: `cargo test --release --lib take_` — 35 passed/2 ignored,
включая новые отказные тесты EISDIR/не-UTF-8 и egui_kittest «две реальные
клики по нечитаемому файлу не меняют ни байта»; `cargo clippy --all-targets`,
wasm `--lib --bins`, Android `--lib` (NDK r27c, API 26), rustdoc lib
`-D warnings` — pass. Полный `cargo test --all-targets` в s11 не гонялся.

### Хендоф сессии 9 (Codex → Claude), история

Baseline: `s7-baseline/`; выводы s9 и воспроизводимый браузерный стенд —
`/home/sc/t/scratch/fretboard_deps_codex_autorun/s9-error-contracts/`.

Исправлены все три прежние строки error-contracts: Declaration проверяет
поддерживаемое написание и MIDI до взвода, без расширения энгармоники;
сохранённый test_note_midi десериализуется сразу в PNote, старый числовой RON
читается, 128/256/переполнения отвергаются по прежней fail-soft политике;
worker encode/decode возвращают Result, postMessage и worker errors сохраняют
диагностику, melody-курсор продвигается после успешной отправки. В mic_probe
ошибка чтения явно отражается в status, panic reader больше не означает тишину.
Также убраны мёртвый fallback workspace и потеря Android-лога при NUL.

Браузер нашёл раннюю панику `Instant::now() - interval`: часы нового worker
могут быть моложе 16/40 мс. Начальное отсутствие публикации/анализа/keep-alive
теперь выражено явно; сохранены 16 мс начального допуска банка и все последующие
интервалы. DSP-формулы, численные эталоны, sample clock, locked §7, H3/H7 и
ремонтный слой не менялись. Строка декларации перенесена к TakeRoll только
для проверки её реального ввода без запуска аппаратного AudioEngine.

Аудит в порядке skill: scoped MCP после repair четырёх stale-skips — healthy/fresh;
fn_body_audit 107 кандидатов, без усечения; clippy до и после чистый.
Stats: 95 src-файлов, 1222→1228 fn, 162→163 struct, 1381→1382 параметра,
parse ERROR 0. Каталог, в том числе egui, сохранён. Option syntax:
34→33 fallback = четыре убраны, три новых `unwrap_or_else(throw_str)` имеют
расходящийся тип `!`, а не подстановку данных; 3 error-кандидата прежние.
Option-полей 60→62: два новых таймера имеют законное состояние «ещё не было».
Semantic на копии без `.claude/`: calls 57 ret/49 param, единственный firm
`oldest` — прежний FP пустой истории; fields 62 поля, 105/2765 доступов и
69/908 полей литералов разрешены, **643 unresolved**, не общий pass.
Compiler nan-clamp: 87 файлов, 4 domain/19 fold; nan-swallow: 86 src-файлов,
4/4 предиката, 0 swallow/order. DSP-кандидаты остаются аудиообласти.
Egui range-order: 45 Known/2 OutsideCompiler test-only. Allowlist не добавлялся.

На итоговом коде: `cargo test --locked --all-targets` — **250 lib + 2 UI passed**,
36 ignored, пять пустых bin harness; clippy all-targets, wasm lib/bins,
Android lib (NDK 27.0.12077973/API 26), rustdoc lib с `-D warnings` — pass.
Есть egui_kittest реального ввода Cb4/E#4/Fb4/B#4/C10/C21/G255 и F5/G9,
RON-проверки прежних чисел и postcard round-trip/error tests.
Trunk и отдельный headless Chromium: canvas/Ready; при clock=1 мс Init(48000)
и 4096 samples работают, искусственный postMessage failure диагностируется,
повторный snapshot **20879 байт побайтово совпадает**, после malformed пакета
worker продолжает обработку; ошибка настоящего worker достигает error event.
Ожидаемые искусственные ошибки не выданы за отсутствие ошибок.
Policy-check 3 пути/96 файлов и diff-check — pass. Физическое аудио,
Android-устройство, ignored probes, mic/getDisplayMedia не проверялись.

## Smell-baseline: охват, backlog и FP

- Scoped MCP healthy/fresh; гиперграф: 6 локальных targets, 1273 items.
  `workspace_stats`, `dead_pub_report` (182), `semantic_overlaps` (1273 seeds,
  4980 пар при 0.8, без усечения), `crate_dependency_metric`,
  `pub_use_pub_type_audit` (0), `unsafe_audit` (1), `mut_static_audit` (0),
  `channel_capacity_audit` (1), `derive_audit(Debug)` (24), `fn_body_audit`
  (107: 90 unwrap, 9 self-recursion, 8 panic) сохранены. Это desktop HIR;
  `pub` и derive — worklist, не разрешение массово сужать API/добавлять Debug.
- Затем обычный clippy; дополнительный проход с `too_many_lines`,
  `cognitive_complexity`, `excessive_nesting` дал 10 уникальных адресов только
  `too_many_lines` (15 сообщений с повторами lib/lib-test), не build-gate.
- Первая команда суиты — `stats`: 1 пакет fretboard, **95 src-файлов,
  1221 fn, 162 struct, 1381 параметр**, 0 файлов с parse ERROR.
  Выполнены `prim --mode all --top 10000 --sites 10`, `range-sub` (8),
  `god-file` (0 grab-bag/5 size-only), `dep-cycle` (1 local/0 cross-cut),
  `co-change` (124 из 249 коммитов; 150 cross-module/96 neighbor пар),
  `option-crutch --mode all` (34 fallback/3 error, 60 полей, 16 co-field
  структур), `frame-ledger` (7 кандидатов/0 после сита), `serial-await` (0).
  Syntax arg-clump: 16 params/7 fields; scan-loop: 9 кандидатов;
  nan-clamp: 5 domain/1 divisor/27 fold; nan-swallow: 4/4 предиката разобрано,
  0 swallow/order.
- Compiler/Dylint выполнены: **arg-clump, iter-chain, feature-envy,
  nan-clamp, nan-swallow, scan-loop, scan-rank, range-order, range-flow,
  key-read**. Основной охват — 86 src-файлов + main.rs; nan-clamp сообщает
  87 файлов. Только host lib/bins/default features, без test targets и
  wasm/Android cfg. Arg-clump: 720 fn/132 struct baskets, 10/6 клумпов;
  iter-chain: 16 сайтов/2 группы; feature-envy: 16 + 7 demoted, JSON помечен
  `pilot_only=true`, подтверждён RA. Nan-clamp: 4 domain/19 fold;
  nan-swallow: 4/4 предиката, 0 swallow/order. Scan-loop/rank: 6 сайтов.
  Range-order: 45 Known + **2 OutsideCompiler** (`analysis_math.rs:303`,
  `sieve.rs:491`, обе test-only функции). Range-flow: 58 HIR fn/104 sinks,
  0 кандидатов, **4 outside-compiler**, 0 params-unresolved. Key-read: 1 Known.
  Первые scan-loop/key-read отвергли изменившиеся тесты (exit 2); приняты
  только повторные `*-compiler-stable.json` с Ran, exit 0.
- Semantic-бинарь собран из установленного tool checkout с `--features semantic`.
  Первичный RA обход ошибочно включил вложенный чужой worktree: эти отчёты
  **не baseline**. Приняты повторные `scoped-*` на отдельной копии текущих
  src/tests/assets и Cargo-файлов без `.claude/`: stats те же 95 файлов,
  HIR обход 98 VFS-файлов/896 fn. Over-borrow 13; envy 16 + 7 demoted;
  cross 0; iter-chain 16 сайтов/2 группы; scan-rank 1 high/1 med/2 low.
  Repack-flow high-signal: 95 файлов/273 constructions/0 находок, это только
  узкая lossless форма. Option calls: 55 ret/49 param, 1 firm-кандидат;
  fields-semantic: 60 полей, **635 unresolved**, разобрано 101/2751 доступов
  и 67/906 полей в литералах — ноль tighten не оправдывает все поля.
  RA range-flow: 69 prefilter/58 HIR fn/104 sinks, 0 кандидатов/params-unresolved.
  Блока потерянных из-за panic тел нет. Копия исходников и сборка удалены;
  команды и исходные результаты сохранены.
- Egui дополнительно: ui-token 164 literal (49 token-home, 13 theme, 102 domain)
  + 19 derived; key-read syntax/compiler согласны. Test-no-assert: **96 файлов,
  282 теста**; до фикса 259 asserts/21 panic-only/2 mute, после 260/20/2;
  5676 unresolved вызовов после фикса — это не сертификат полноты.
  `calc-in-panel` без политики дал exit 2; временный override DSP-дома
  на одном пакете дал **0 индексированных файлов/имён**, хотя exit 0.
  Инструмент ищет межкрейтовые вызовы, поэтому ноль класса A не засчитан.
  Класс B (10 функций) — только worklist геометрии/панелей.
- `half-migration` — exit 2: нет пакетов с библиотекой алгебры, класс неприменим.
  Grid-text-color не имеет канонического helper/общего токена сетки fretboard;
  SQL, MD/геокоординаты, Project/undo-mutations и пара computed/live model
  не являются доменами этого приложения. Соответствующие policy-детекторы
  не покрыты; чужие имена/политику не заимствовали. Отсутствие политики,
  exit 2, OutsideCompiler и unresolved нигде не объявлены pass.

### Адресный backlog

P1 — подтверждённая ошибка внешнего ввода; P2 — полезная мишень/проверка
контракта, ещё не приговор; P3 — низкий приоритет. Порядок областей прежний.

| Область / приоритет | Адрес и следующий конкретный разбор |
|---|---|
| error-contracts — закрыто s11 | load_marks/MarksFile и PITCH_BENCH_LIMIT исправлены (см. хендоф). Остальные env defaults pitch_bench означают отсутствие фильтра/переопределения; instrument_filter None при unset законен. |
| reuse-and-boundaries — закрыто s22 | Повторный прогон на текущем дереве (Dylint, exit 0, `stats` 103 файла/1410 fn): iter-chain 15 сайтов/**0 групп** (было 2: все поиски `AudioInputOption` теперь внутри `AudioInputList`); dep-cycle 0 cross-cut/1 local (`note ⇄ pitch`, ожидаем); feature-envy 22 (6 demoted); arg-clump 12 param/6 field клумпов. Исправлено: `audio::input_route` (схема id + навигация), `Tuning::fretted` (4 копии), `target_frets()` от `VISIBLE_FRETS` вместо `0..=18`, `HOVER_SLOP` от `NOTE_PILL` вместо 34×22, мёртвый `_scale`, `Scale::notes` → `&[PCNote]`. FP и передачи — ниже. |
| audio-code-smells — закрыто s23 | Клумп → `core::PipelineLinks` (оба pipeline, native `workers`, wasm `worker`, тест-нота, `test_rig`); `push_samples(samples, now, &links)` — одна функция на pipeline. Очередь команд: все отправители — клики и разовые события (восстановление, выдача разрешения), канал оставлен без границы; `audio_thread_main` берёт пачку `try_iter` и сворачивает серию `SwitchInput/ReopenInput/SetMonitorEnabled` в одну пересборку (`fold_capture_commands`, тест на итог = поочерёдному), повтор «снять+открыть» → `rebuild_capture`. Ignored-диагностика реплея через настоящий audio-тред проходит. `sqrt_warp`: копия `rtswipe::sqrt_warp_into` удалена, канон в `swipe` с `assert!(m >= 0.0)` — все источники (`|X|`, магнитуды/мощности банка, их линейные интерполяции/сплаты) неотрицательны по построению; реальные пробы и `rtswipe_rpa_on_corpus` проходят. Дубль выбора f32-выхода 48 кГц (`range-order` imp.rs:790/output.rs:138) → `output::synth_output`. Свежий Dylint (91 файл, exit 0): nan-clamp 2 domain/18 fold, nan-swallow 4 предиката, range-order 49 (2 OutsideCompiler — те же test-only). Отчёты не сохранены (scratch удалён). |
| ui-code-smells — закрыто s24 | Прогон на текущем дереве (`stats` 103 файла/1421 fn, Dylint exit 0, 90 файлов): range-order 46 known/2 OutsideCompiler (те же test-only), range-flow 0 кандидатов (63 HIR fn/109 sinks/5 outside), key-read 1 (Escape take_roll, FP ниже), ui-token 139 literal/58 derived (advisory, без закрытых зон). Исправлено: (1) `take_roll.rs` draw_marks `from_min_max(x0, x1)` — порядок держался только на конструкторе `NoteMark`, а `load_marks` десериализовал строку мимо него (файл правится руками); теперь `#[serde(try_from = "MarkLine")]` → `NoteMark::spanning`: обратная строка нормализуется, пустая/нечисловая — отброшена как битая, поле `interval` приватно с геттером, `NoteMark::new → Option` (отсев промаха из `mark_click` переехал туда же, мёртвый `seconds()` снят). (2) `pianoroll::plot_rect` при пейне уже гуттеров (egui_tiles ужимает до 32 px) давал plot шириной ≤ 0; `px_per_second` = 0 → драг `dx/0` → окно тейка `inf..inf` → NaN навсегда. `Gutters::roll_width` (пол `MIN_PLOT_W` = 64 px, излишек скроллит пейн) — у тейк-ролла и живого ролла; kittest `a_roll_in_a_pane_narrower_than_its_gutters_survives_a_drag` по образцу `pane_ui` (до фикса plot −42 px). Проверки: lib 310 + UI 2 passed, clippy all-targets 0 warnings, wasm `--lib --bins`, Android `--lib`, rustdoc -D warnings. Остальные range-order UI (live_analysis/resonator/scale_finder `rect ± const`) — только отрисовка без состояния: вывернутый rect ничего не рисует, ввод от него не считается. |
| remaining-findings — закрыто s25 | `main.rs` unsafe `subsecond::apply_patch` (Safety subsecond 0.7.10: «malformed table — crash»): комментарий называет фактическое основание — адрес devserver есть в env только у процесса, запущенного `dx serve`, таблица собрана им же под этот build, адреса ребазируются по `aslr_reference` из рукопожатия; `for_pid` лишь маршрутизирует. `PatchError` (dlopen) → `eprintln` и ждать следующий патч вместо `unwrap` (паника тихо убивала поток hot reload); неудачный connect тоже печатается. Живой hot-patch под `dx` не прогонялся. Политика `.code_smell.toml` (ui_token/key_read/test_no_assert) без allowlist — устаревать нечему. Allow-атрибуты: `pianoroll::draw_right_scale` `too_many_arguments` при 7 аргументах (порог >7) — устарел, снят; `draw_pitch_roll`/`staff::draw_note` (10) → `expect` с reason; `core::set_shared_error` → `cfg_attr(wasm32, expect(dead_code))`, `sieve::ScoringVariant` → `cfg_attr(not(test), expect(dead_code))` — теперь компилятор сам скажет, когда исключение перестанет быть нужным. Проверки: clippy all-targets, wasm `--lib --bins`, Android `--lib` — 0 warnings (линты активны: контрольный `-W too_many_lines` дал 11); lib 310 passed release; rustdoc -D warnings. MCP dead_pub_report — 199 (рост от новых модулей); все проверенные по тексту имена имеют потребителей, это «pub шире нужного» в lib с bins/tests — сужать массово не стали. derive_audit Debug — 25: движки/виджеты/App (замыкания, хэндлы) и Copy-DTO без потребителя `{:?}`; добавлять без потребителя — работа ради счётчика. |
| smell-validation — закрыто s26 | Дельта к baseline s7 (дерево выросло: `stats` 95→**103 файла**, 1221→1426 fn, 162→175 struct, 1381→1597 params, 0 parse ERROR). **MCP** (healthy/fresh, гиперграф 6 targets): unsafe 1 (`main.rs` hot-patch; `has_safety_comment=false` — SAFETY стоит, но 11 строк над блоком, окно эвристики 5 строк), mut_static 0, pub_use 0, channel 1 (команды audio-треда, решено s23), dead_pub 182→199, Debug 24→25, fn_body 107→117 — worklist, причины в строке s25. **Clippy** all-targets 0. **Syntax**: range-sub 8→7, god-file grab-bag 0 / size-only 5→8 (рост take_roll 2795 LOC, pitch_bench, melody — однородные движки/виджеты), dep-cycle 0 cross-cut/1 local (`core_types` note⇄pitch), co-change 148/282 коммитов (193 cross-module/113 neighbor), option-crutch 34/3→**33/3** (3 «ошибки» — `Declaration::parse`, env `PITCH_BENCH_INSTRUMENT`, `list_takes` пропуск чужого WAV: все задокументированный законный None), S-C1 park 62/62, S-C4 0, frame-ledger 0, serial-await 0, test-no-assert 282→346 тестов (324 asserts/20 panic-only/2 mute — те же DSP-пробы), ui-token 164→139 literal (+58 derived), policy-check 0, half-migration exit 2 (нет библиотеки алгебры — не pass, неприменимо). **Dylint** (90–91 файл, host lib+bins, exit 0): arg-clump 10/6 (как baseline), iter-chain 16/2→15/**0**, feature-envy 16+6, nan-clamp domain 4→**2**/fold 18, nan-swallow 6 предикатов/0 swallow/order, scan-loop 6 сайтов, scan-rank 4 high/1 med/1 low, range-order 45→46 known/2 OutsideCompiler (те же test-only), range-flow 0 (63 HIR fn/109 sinks/5 outside), key-read 1 (Escape, FP). **RA** (semantic-бинарь собран в scratch, чистая копия src/tests/assets/Cargo без `.claude`/worktrees, 108 VFS-файлов, блока потерянных тел нет): over-borrow 13→14, cross 0, envy 16+6, iter-chain 15/1 группа, scan-rank, range-flow 0 (outside 0), option calls firm 1 (`MelodyHistory::oldest` — FP ниже), fields-semantic park 50/62 при **706 unresolved** (не сертификат), repack-flow firm 0→**1→0**. Исправлено: `AudioEngine` и `AudioContext` хранили `shared/settings/input_gain/input_level` четырьмя полями, `build` повторял `PipelineLinks::new` с теми же дефолтами, `pipeline_links()` пересобирал набор на каждый воркер — теперь одно поле `links: PipelineLinks`, `play_test_note_thread(midi, links)` подменяет только гейн (`..engine_links`). Проверки: clippy all-targets 0, lib 310 + UI 2 passed (release), ignored `a_take_replayed_through_the_engine_draws_a_line` (настоящий audio-тред, 487 кадров/467 voiced), wasm `--lib --bins` 0, Android `--lib` 0, rustdoc -D warnings. Остаток — ниже. |

**Остаток после серии (P3, без подтверждённого дефекта):** `take_panel.rs:190` скан `takes` на строку корпуса — O(corpus × takes) за кадр, оба — десятки файлов `testdata/` и дублей сессии; чинить только при росте корпуса (замер). Dead-pub 199 и Debug 25 — сужение/добавление без потребителя не делаем. God-file size-only 8 — без связного инварианта не дробить. Ui-token: шкала кегля (32 `size(12.0)`) — продуктовая типографика, нужен токен шрифтов, если Стас захочет. MCP `unsafe_audit` не видит SAFETY дальше 5 строк — ограничение инструмента, не кода.

### Уже разобранные FP и неизменяемые решения

- `MelodyHistory::oldest` (`audio/types.rs:258`) **не ужесточать** по единственному
  unwrap caller: пустая/очищенная история законна, `.front()` действительно None.
  `Declaration::parse` возвращает None для ещё не принятой/неподдерживаемой ноты;
  проверка переводимости в MIDI добавлена в сессии 9. Новые checked-конверсии
  также имеют реальный отказ предусловия, не требуют снятия Option.
- `workers.rs:145` — **полный** `batch.drain(..)`, хвоста для сдвига нет;
  это не MidCut O(N²). Поиск pYIN ограничен `N_THRESHOLDS`, что видно в коде,
  а не доказывается эвристикой «Vec::new ⇒ константа». Строковые contains
  в классификации устройств перебирают фиксированный набор маркеров.
  Реальный high-кандидат `take_panel.rs:177` (corpus × takes) требует
  scaling-проверки до оптимизации, не выдан за измеренную проблему.
- Arg-clump signatures `egui_tiles::Behavior` определены внешним трейтом;
  `ANote/Accidental/Octave`, `RollMapping`, wire `Latest/WorkerSnapshot` —
  доменные бандлы/граница, не повод слить независимые модели.
  Envy рисовалки к DTO не переносится в `core_types`/DSP; читать как вопрос
  сужения UI borrow. MCP 9 «self-recursion» — совпадения имён методов разных
  типов (`new`, `name`, `sanitized`, делегирование tracked_bins), не рекурсия.
- `take_roll.rs:976` Escape отменяет незавершённую отметку, второго читателя
  в src нет; конфликт не подтверждён, для изменения фокуса нужен kittest.
  `take_roll.rs:620,657` заранее делают `whole.max(MIN_...)`: порядок clamp
  обеспечен кодом. Цвета спектра/высоты и локальные const разрешены `tokens.rs`.
  Два MUTE и большинство PANIC-ONLY — диагностические DSP/preview probes;
  не придумывать численный эталон вместо их роли.
- reuse-and-boundaries (s22). Feature-envy: 11 хитов из 16 — панель рисует свой DTO
  (`AnalysisSettings`, `ResonatorReading`, `TunerReading`, `DroneState`, `ScaleFinderConfig`,
  `RollMapping`, `HoveredNote`…), переносить рисовалку в `audio::types` нельзя;
  `hovered_note`/`filtered_tuner_targets` после `Tuning::fretted` только зовут методы модели; `MethodScores::blended` — симметричное
  взвешенное среднее двух одинаковых бандлов; `PyinFrontend::frame`, `SalienceDecoder::decode`
  — DSP, не трогаем. Arg-clump: `DroneSynth` — осознанный realtime-снимок `DroneState`
  (u8-ноты, samples_per_step, таблица частот), не дубль; `take_roll::Marking` — взведённая
  полуотметка до `NoteMark`; `Chord`/`Scale` — разные модели (Chord только в тестах);
  (string, fret) в `TunerTarget`/`ResonatorTarget`/`HoveredNote` — новый тип не оправдан.
  `cpal_device_display_name` в `bin/mic_probe.rs` — отдельный bin без доступа к приватному
  `native::imp`; расширять API ради 5 строк не стали. Обёртки `push_samples` двух pipeline и
  arg-clump `(shared, settings, input_gain, input_level)` переданы в audio-code-smells.
  Сужение: `kind_of`/монитор узнают системный звук по id только у Pulse-монитора и WASAPI
  loopback; прежняя проверка `.monitor` у не-Pulse id (такие id движок не строит) снята.
- audio-code-smells (s23). Nan-clamp domain `sieve.rs:425` (`MAGNITUDE_FLOOR`, −200 дБ) и
  `trellis.rs:322` (`EMIT_EPS`) — задокументированные полы под log(0), не NaN-затычки. 18 fold
  `fold(0.0|−∞, f32::max)` — пик неотрицательной колонки; `trellis.rs:371` отдельно проверяет
  `is_finite` у −∞. Nan-swallow `spectral_yin.rs:152` (`period > 0 && is_finite → None`) —
  настоящий отказ: после октавного деления `best/2` не минимум CMNDF, вершина параболы может уйти
  за полулага и дать период ≤ 0; эталон детектора не трогаем. `wav_diagnostic.rs:41` — Err на
  входе WAV, правильно. Scan-loop `pyin.rs:131`, `devices.rs:299/301`, `workers.rs:145` — FP
  выше. Монитор (`build_monitor_output`) в `synth_output` не сведён: он подбирает частоту под
  вход и при её отсутствии берёт `default_output_config`, это другой контракт.
- ui-code-smells (s24). `too_many_lines`: `controls::draw_controls` (280), `draw_resonator_fft_config_tab`,
  `drone_panel`, `scale_finder::panel`, `take_roll` show, `snail::draw_spiral_chart_sized` — линейная
  раскладка одной карточки или одна отрисовка; связного инварианта для выноса нет, дробить ради LOC
  запрещено. 9 копий `TEXT_HINT + size(12.0)` в `controls.rs` — следствие отсутствия токенов
  кегля во всём `ui::tokens` (32 `size(12.0)` по src): это продуктовая шкала шрифтов, не локальный
  хелпер. Key-read Escape (`take_roll`) — единственный читатель клавиш, FP. Range-order
  `roll_motion.rs:335`, `take_roll` clamp `(whole - span).max(0.0)` — порядок обеспечен кодом.
- smell-validation (s26). RA iter-chain группа `AudioInputOption` by `kind` — все 3 сайта
  внутри самого `AudioInputList` (`has_kind`, `preferred`): это и есть `find(key)` владельца,
  Dylint её не считает. Scan-loop `input_route.rs:86` — фиксированный набор маркеров, как
  `devices.rs:299/301`. Repack-flow advisory 12 — публикация снимков/DTO (`TunerReading`,
  `AnalysisFrame`, `PersistentState`, `ResonatorReading`, `TunerTarget`) с преобразованиями.
  Arg-clump геометрии грифа (`Range<f32>`, `Range<Fret>`, `Fret`…, 6 потребителей) и range-sub
  `geometry.rs:183–211` — пара `fret_position_log/linear` над уже типизированным диапазоном
  ладов; `PitchWindow::drag` (`FlingHand`, `Semitones`, `SemitonesPerSec`) — один потребитель.
- Locked §7, H3/H7, ремонтный слой, sample clock, две staff-линейки и
  независимость pitch/heat сохранены. Чужая `.claude/` не изменялась.
