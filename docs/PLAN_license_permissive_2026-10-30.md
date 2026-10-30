# План: пермиссивная лицензия и чистка от GPL-производного кода (2026-10-30)

Репозиторий `enomado/fretboard` публичный и до сих пор без лицензии. Решение
Стаса 2026-10-30: лицензия пермиссивная, **GPL не будет ни в каком виде**.
Код, повторяющий детали реализации копилефт-проектов, заменить собственной
реализацией по опубликованным первоисточникам.

## Исходный аудит (Claude, 2026-10-30)

- `Cargo.lock`, 502 пакета: GPL только как альтернатива в двойных лицензиях
  (`self_cell` Apache-2.0 OR GPL-2.0, `r-efi` MIT OR Apache-2.0 OR LGPL) —
  берётся пермиссивная ветка. Своей лицензии нет только у `fretboard`.
- `src/audio/dsp/yinfft.rs` намеренно повторяет `pitchyinfft.c` aubio (GPL-3):
  таблица весов 34 точки (`spectral_weight`, строки ~148–157) и порядок
  f32-интерполяции «как у эталона» ради побитовой близости. Это и чинится.
- `tools/` запускает aubio (WASM Singing Carrots) и Tuner (moekadu) как внешние
  программы; их бинарники и исходники в репо не лежат. `testdata/yinfft_oracle.json`
  — числа вывода aubio, не код. Это допустимо как внешний оракул.
- SWIPE (`rtswipe.rs`, по диссертации Camacho и `swipep.m`), pYIN, решето —
  свои реализации по публикациям; лицензию `swipep.m` проверить в пункте `sweep`.

## Решения

- Лицензия: `MIT OR Apache-2.0` (стандарт экосистемы Rust): `LICENSE-MIT`,
  `LICENSE-APACHE`, `license = "MIT OR Apache-2.0"` во всех `Cargo.toml`
  репозитория, раздел License в README. Правообладатель в MIT —
  «The fretboard authors».
- Взвешивание спектра YINFFT — по опубликованной аналитической формуле передачи
  наружного/среднего уха (Terhardt 1979, `A(f) = −3.64·f^−0.8 + 6.5·exp(−0.6·(f−3.3)²)
  − 10⁻³·f⁴`, f в кГц, дБ). Реализовывать по формуле, **не читая** исходники aubio
  (clean room). Сверка с `testdata/yinfft_oracle.json` остаётся внешней, с допуском,
  а не «бит в бит»; побитовое совпадение больше не цель.
- Модуль переименовать в `spectral_yin` (тип, детектор, документы). Сохранённые
  настройки пользователей (desktop `app.ron`, Android) со старым именем обязаны
  читаться: serde-алиас, тест на старое значение.
- Публичную историю git не переписывать: исправление и лицензия — с текущего коммита.

## Очередь

<!-- AUTORUN_TASKS_START -->
- [x] `license-files`: LICENSE-MIT, LICENSE-APACHE, поле `license` во всех
  `Cargo.toml` (корень, `probes/*`, прочие крейты), раздел License в README.
  Проверка: `cargo metadata` показывает лицензию у всех своих пакетов.
- [x] `yinfft-clean-room`: переписать `spectral_weight` по формуле Терхардта,
  убрать таблицу и порядок интерполяции aubio, убрать из комментариев/доков
  формулировки «повторяем реализацию aubio» (ссылка на aubio остаётся только как
  на внешний оракул сравнения). Тест против `yinfft_oracle.json` перевести на
  измеренный допуск с объяснением. Перемерить бенчмарк YINFFT `--release` на голосе
  и скрипке (`PITCH_BENCH_INSTRUMENT`), до/после — в `docs/pitch_benchmark.md`.
  Константы по корпусу не подбирать. Если точность заметно упала — записать цифры
  в «Открытые вопросы», не откатывать к таблице aubio.
- [x] `rename-spectral-yin`: `yinfft` → `spectral_yin` в коде, тестах, tools,
  доках, UI-подписях; serde-алиас старого имени + тест чтения старых настроек;
  в module-doc сослаться на YIN (de Cheveigné, Kawahara 2002) и spectral YIN
  (Brossier 2006). Имена файлов эталона в `testdata/` и tools можно оставить,
  если они описывают именно вывод aubio.
- [x] `peak-comb-remove` (Стас 2026-10-30: убрать): удалить вспомогательный
  детектор-мерило, его модуль и отдельный документ, выбор в приложении
  и в `pitch_bench`, ветки в `core.rs`, `melody.rs`, `window_frontend.rs`,
  `types.rs`, `mod.rs`. Сохранённые настройки, где выбран этот детектор, обязаны
  читаться: явная миграция старого значения на детектор по умолчанию + тест.
  Из доков (`pitch_benchmark.md`, `detector_hypotheses_plan.md`, `note_detection.md`,
  `harmonic_sieve.md`) убрать описание его устройства и констант; общие выводы о
  других детекторах оставить. Происхождение модуля нигде не упоминать, в том числе
  в сообщении коммита («убрать вспомогательный детектор-мерило»). Проверка:
  поиск прежнего имени модуля по git пуст, тесты затронутых модулей `--release`, сборка wasm.
- [x] `sweep`: свип всего репо (src, tools, tests, testdata, docs, android, probes)
  на код, перенесённый из копилефт-источников или источников без лицензии;
  лицензия `swipep.m` и всех упомянутых эталонов (pitch-benchmark, SwiftF0, CREPE и т.д.)
  с первоисточника. Находки чинить в этой же сессии или записать в «Открытые вопросы».
  Добавить проверку лицензий зависимостей (`cargo deny check licenses` с allowlist
  пермиссивных лицензий), если `cargo-deny` доступен; иначе записать команду ручной проверки.
<!-- AUTORUN_TASKS_END -->

## Свип 2026-10-30

Охват git-дерева на входе в сессию: 159 файлов, включая 102 в `src`, 12 в `tools`,
2 в `tests`, 2 в `testdata`, 16 в `docs`, 1 в `android`, 6 в `probes`,
а также корневые конфиги и `assets`. Проверены указания на перенос кода,
copyright/лицензии, ссылки на внешние реализации и границы их использования.
В `src` не найдено новых переносов из копилефт-источников: SWIPE′, pYIN и
решето описаны через публикации и собственные структуры/формулы;
Spectral YIN использует аналитические веса. Это ревью текущих файлов,
не восстановление всей истории авторства. Исходники aubio не открывались.

Внешние эталоны и проекты из обзора проверены по следующим первоисточникам.
Лицензия кода не подменяет отдельные условия весов модели или её датасета.

| Источник | Лицензия / граница использования |
|---|---|
| [`pitch-benchmark`, закреплённый `87982db2`](https://github.com/lars76/pitch-benchmark/blob/87982db236ac7fd05bf2cda4ed39331bafecb7fc/LICENSE) | MIT; `swiftf0_oracle.py` импортирует внешний checkout из `datasets/reference`, в git его нет. Файл лицензии на этом коммите получен напрямую с GitHub. |
| [SwiftF0 0.1.2](https://github.com/lars76/swift-f0/blob/v0.1.2/LICENSE) | MIT; именно эта версия закреплена в двух Python-пробах. Код/ONNX устанавливаются извне, в приложении и git отсутствуют. |
| [CREPE](https://github.com/marl/crepe/blob/master/LICENSE) | MIT; только обзор и опубликованные результаты, код/веса не включены. |
| [RT-SWIPE авторов CMMR 2025](https://github.com/groupmm/real_time_swipe/blob/main/LICENSE) | MIT; наша реализация использует собственный log-grid kernel и FFT-фронтенд, внешний пакет не подключён. Лицензия этого проекта не устанавливает лицензию `swipep.m`. |
| [`swipep.m`, авторский адрес](https://www.cise.ufl.edu/~acamacho/publications/swipep.m) | Не подтверждена: timeout. [Сообщение самого Camacho](https://www.auditory.org/postings/2008/676.html) подтверждает публикацию файла, но не содержит лицензии. MATLAB-файла в git нет; публичность не принимается за разрешение на перенос. См. открытый вопрос. |
| [aubio](https://github.com/aubio/aubio/blob/master/COPYING) / Singing Carrots | aubio — GPL-3.0; лицензия сайта и его JS отдельно не установлена. Наши CJS-файлы — адаптеры запуска предоставленных пользователем JS/WASM во внешнем процессе. Кода/бинарников aubio и JS сайта в git нет; JSON — только численные результаты на синтетических сигналах. |
| [Tuner `961de776`, COPYING](https://codeberg.org/thetwom/Tuner/src/commit/961de77619c52076304bc3d6a28c51f712d71acb/COPYING) | GPL-3.0; файл получен напрямую с Codeberg и совпадает с локальным внешним checkout. Python компилирует его DSP с нашими Kotlin I/O-заглушками в `datasets/reference`, затем запускает JVM; полученный jar не включён в git и приложение. |
| [Tartini 1.2, авторский сервер](https://www.cs.otago.ac.nz/graphics/Geoff/tartini/download/src/tartini1.2.tar.gz) | Лицензия именно архива 1.2 не подтверждена: TLS handshake failure. [Форк Tartini](https://github.com/Guildenstern/Tartini/blob/master/LICENSE.txt) содержит GPL-2.0, но это не замена первоисточнику версии 1.2. В репо только описание, ни кода, ни адаптера. |
| [pYIN Vamp](https://github.com/c4dm/pyin/blob/default/COPYING), [Praat](https://github.com/praat/praat.github.io/blob/master/docs/manual/License.html) | GPL-2.0 / GPL-3.0-or-later; код этих проектов не подключён и не включён. Наш pYIN описывает вероятностную модель Mauch–Dixon; упоминание алгоритма не означает использование Vamp. |
| [PESTO](https://github.com/SonyCSLParis/pesto/blob/master/LICENSE.md), [TAPE](https://github.com/MTG/tape/blob/main/LICENSE) | LGPL-3.0 / AGPL-3.0; только научный обзор, не кандидаты на включение их кода в приложение при принятой политике. |
| [PENN](https://github.com/interactiveaudiolab/penn/blob/master/LICENSE), [HarmoF0](https://github.com/WX-Wei/HarmoF0/blob/main/LICENSE), [FCPE](https://github.com/CNChTu/FCPE/blob/main/LICENSE) | MIT; только обзор, код/веса не включены. |
| [RMVPE](https://github.com/Dream-High/RMVPE/blob/main/LICENSE), [Basic Pitch](https://github.com/spotify/basic-pitch/blob/main/LICENSE), [MT3](https://github.com/magenta/mt3/blob/main/LICENSE) | Apache-2.0 у кода; только обзор, моделей в git нет. |
| [hFT-Transformer, код](https://github.com/sony/hFT-Transformer/blob/master/LICENSE-CODE) и [checkpoints](https://github.com/sony/hFT-Transformer/blob/master/LICENSE-CHECKPOINTS.md) | MIT у кода, CC BY-NC-SA 4.0 у checkpoints; только ссылка в обзоре. |
| [SPICE, карточка модели Google](https://github.com/tensorflow/tfhub.dev/blob/master/assets/docs/google/models/spice/2.md) | CC BY-NC 4.0 у модели; только обзор. |
| [SWIPE-tiny, публикация](https://arxiv.org/abs/2507.11233) | Репозиторий из обзора `dsuedholt/neural-pitch-swipe` по-прежнему 404, лицензия кода/весов не подтверждена; в git только изложение статьи. |
| [librosa](https://github.com/librosa/librosa/blob/main/LICENSE.md), [mir_eval](https://github.com/mir-evaluation/mir_eval/blob/main/LICENSE.txt) | ISC / MIT; librosa — внешний Python-пакет проб, mir_eval — определение метрики в документации; их исходники не вендорятся. |
| [MedleyDB Python/metadata](https://github.com/marl/medleydb/blob/master/LICENSE), [MDB-stem-synth](https://zenodo.org/records/1481172) | MIT у репозитория метаданных; CC BY-NC 4.0 у корпуса и аннотаций. Загрузка и результаты остаются в игнорируемом `datasets/`, разрешения на распространение корпуса под MIT/Apache нет. |

`tests/fixtures/workspace_egui_tiles_0_17_1.ron` — сериализованные данные
совместимости, `yinfft_oracle.json` — вывод внешнего оракула; чужого исходного
кода в этих файлах нет. WAV из `testdata` — собственные записи, игнорируются git.
Android XML и lifecycle-проба — проектный код; JNI-проба дублирует наш glue,
а не исходник внешнего детектора. Поиск импортов и ссылок не выявил включения
внешних копилефт-реализаций в Rust/wasm/Android.

Исправлена находка вне DSP: `assets/fonts/NotoMusic-Regular.ttf` версии 2.003
имеет встроенные copyright и OFL-метаданные, но рядом не было текста лицензии.
Добавлен `assets/fonts/OFL.txt` из [Google Fonts](https://github.com/google/fonts/blob/main/ofl/notomusic/OFL.txt),
copyright совпадает с name table шрифта; README теперь явно отделяет лицензию
шрифта от лицензии кода. Данные и бинарник шрифта не менялись.

Политика зависимостей — корневой `deny.toml`: только пермиссивные лицензии
кода; OFL-1.1 и Ubuntu-font-1.0 разрешены адресно для шрифтов
`epaint_default_fonts = 0.37.0`. Ветви GPL/LGPL не разрешены, для `self_cell`
и `r-efi` выбираются Apache/MIT. Проверка охватывает dev/build-зависимости
и все target-ветви, отдельный manifest lifecycle-пробы проверяется отдельно.
Синтаксис сверен с [документацией cargo-deny](https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html).
`cargo-deny` на машине отсутствует, поэтому **его проверка не выполнена**.
Команды ручного запуска после установки, из корня репозитория:

```sh
cargo deny --locked check licenses
cargo deny --locked --manifest-path probes/lifecycle_probe/Cargo.toml check licenses
```

## Состояние

2026-10-30, сессия 5: `sweep` завершён с явно указанными ограничениями
первоисточников выше и вопросами ниже. Добавлены OFL для Noto Music,
политика `deny.toml`, команды проверки двух Cargo-графов и указание
CC BY-NC корпуса. Rust, Kotlin, Python, JS, JSON-эталон, `note_detection.md`
и locked-решения детекторов не менялись.

Проверены `cargo metadata --locked --offline` для корня (502 пакета) и
`probes/lifecycle_probe` (55): лицензия есть у каждого пакета, выражения
метаданных допускают разрешённую ветвь с адресным шрифтовым исключением.
Это проверка деклараций, не сканер содержимого лицензий cargo-deny.
Проверены TOML-синтаксис политики, текст OFL против официального файла
(без различий, кроме концевого пробела) и `git diff --check`.
Логи — `datasets/bench_runs/license_s5_{audit,metadata_root,metadata_probe,cargo_deny}.log`
вне git. Scoped MCP сообщил degraded/неизвестную свежесть и старые пути;
результаты его поиска не использовались как доказательство полноты свипа.
Сборка, тесты и корпусные бенчмарки в сессии 5 не запускались: расчётный
код, форматы и зависимости не менялись. Предыдущие release-проверки
сессии 4 остаются в `datasets/bench_runs/license_s4_*`.
Временный каталог сессии удалён перед завершением.

Очередь пуста. **STOP: назначенные пункты завершены; новые работы и решения
по открытым вопросам требуют отдельного назначения Стаса.**

## Открытые вопросы

- Лицензия авторского `swipep.m` не подтверждена: авторский URL недоступен,
  публичное сообщение автора лицензии не содержит. Не переносить MATLAB-код
  и не выдавать MIT стороннего RT-SWIPE за лицензию этого файла. Если понадобится
  сам эталон/перенос, нужен доступный авторский license notice или разрешение автора.
  В `src/audio/dsp/rtswipe.rs` остаются сравнения с MATLAB в комментариях к
  `window_ladder`, `blend` и `blend_weights`; это численные правила окна,
  нормировки и интерполяции, реализованные собственными структурами. Сам по себе
  этот аудит не устанавливает права на исходник MATLAB или всю историю авторства.
- Не подтверждены условия именно авторского архива Tartini 1.2 (TLS-отказ)
  и кода/весов SWIPE-tiny (указанный авторами репозиторий 404). Они остаются
  литературными ссылками; включать их код/веса по этому аудиту не разрешено.
- `cargo-deny` отсутствует: запустить две записанные команды при его появлении;
  не считать проверку метаданных эквивалентной его проверке файлов лицензий.
- После аналитического взвешивания шумовая озвученность ухудшилась:
  голос 20/10 дБ — высота в тишине 5.05→6.65% / 9.84→13.85%,
  дробление 3.93→4.93 / 8.10→10.62; скрипка 10 дБ — 3.50→4.85%
  и 5.75→7.45. Максимальное падение лучшего RPA — скрипка 10 дБ,
  89.72→89.52%. На JSON семь окон меняют минимум (макс. Δ 5946.43 ¢),
  на ступеньках один переходный кадр отличается на октаву. Это сравнение
  разных весовых функций, не эквивалентность. Нужна позиция Стаса по
  допустимости шумовой регрессии и отдельной дальнейшей работе над ней;
  параметры по корпусу не подбирались, возврата к таблице нет.
- Публичная история git сохраняет удалённые файлы; переписывать ли её —
  отдельное решение Стаса, серия историю не трогает.
