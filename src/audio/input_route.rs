//! Схема id аудиовходов нативного движка и навигация по списку входов.
//!
//! Id входа — строка с префиксом бэкенда: `pulse::<имя источника>`,
//! `cpal::<DeviceId>`, `cpal-loopback::@DEFAULT_OUTPUT@`. Её строит
//! `native::imp::devices`, разбирает захват, а UI по ней же решает, системный ли
//! это звук и чем подписать маршрут. Раньше UI держал свою копию префиксов
//! строковыми литералами; теперь схема живёт здесь одна, а UI получает
//! [`InputRoute`] и сам выбирает слова.
//!
//! Web-движок строит свои id (`mic::…`, `system`): для этой схемы они
//! [`InputRoute::Custom`], а вид входа UI берёт из списка ([`AudioInputList`]).

use crate::audio::types::{
    AudioInputKind,
    AudioInputOption,
};

pub(crate) const PULSE_INPUT_ID_PREFIX: &str = "pulse::";
pub(crate) const PULSE_DEFAULT_SOURCE_ID: &str = "pulse::@DEFAULT_SOURCE@";
pub(crate) const PULSE_DEFAULT_MONITOR_ID: &str = "pulse::@DEFAULT_MONITOR@";
pub(crate) const CPAL_INPUT_ID_PREFIX: &str = "cpal::";
pub(crate) const CPAL_LOOPBACK_ID_PREFIX: &str = "cpal-loopback::";
#[cfg(target_os = "windows")]
pub(crate) const CPAL_DEFAULT_OUTPUT_LOOPBACK_ID: &str = "cpal-loopback::@DEFAULT_OUTPUT@";

/// Маршрут захвата, прочитанный из id входа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputRoute {
    /// `pulse::@DEFAULT_SOURCE@` — живой дефолтный источник, выбранный сервером.
    PulseDefaultSource,
    /// Монитор выхода через Pulse/PipeWire: `@DEFAULT_MONITOR@` или источник
    /// `<sink>.monitor` (так Pulse называет мониторы синков).
    PulseMonitor,
    /// Любой другой конкретный источник Pulse/PipeWire.
    PulseSource,
    /// Выход Windows, захваченный через WASAPI loopback.
    CpalLoopback,
    /// Прямое устройство CPAL; `compat` — ALSA-обёртка (plug/dmix/default…),
    /// которая на Linux обычно добавляет буферизацию или ресемплинг.
    CpalDevice { compat: bool },
    /// Id вне этой схемы (web-движок, руками отредактированные настройки).
    Custom,
}

impl InputRoute {
    pub fn classify(id: &str) -> Self {
        if let Some(name) = id.strip_prefix(PULSE_INPUT_ID_PREFIX) {
            if id == PULSE_DEFAULT_SOURCE_ID {
                Self::PulseDefaultSource
            } else if name.ends_with("@DEFAULT_MONITOR@") || name.ends_with(".monitor") {
                Self::PulseMonitor
            } else {
                Self::PulseSource
            }
        } else if id.starts_with(CPAL_LOOPBACK_ID_PREFIX) {
            Self::CpalLoopback
        } else if id.starts_with(CPAL_INPUT_ID_PREFIX) {
            Self::CpalDevice {
                compat: is_compat_cpal_id(id),
            }
        } else {
            Self::Custom
        }
    }

    /// Маршрут снимает то, что играет система, а не микрофон. Через такой вход
    /// мониторить нельзя: монитор вернул бы в выход его же звук.
    pub fn captures_system_output(self) -> bool {
        matches!(self, Self::PulseMonitor | Self::CpalLoopback)
    }
}

fn is_compat_cpal_id(input_id: &str) -> bool {
    let lowered = input_id.to_lowercase();
    [
        "default",
        "pulse",
        "sysdefault",
        "front:",
        "surround",
        "plug",
        "dmix",
        "dsnoop",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
}

/// Список входов, который показывает UI: снимок `AudioEngine::available_inputs`.
#[derive(Clone, Debug, Default)]
pub struct AudioInputList(Vec<AudioInputOption>);

impl AudioInputList {
    pub fn new(options: Vec<AudioInputOption>) -> Self {
        Self(options)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, AudioInputOption> {
        self.0.iter()
    }

    pub fn find(&self, id: &str) -> Option<&AudioInputOption> {
        self.0.iter().find(|option| option.id == id)
    }

    pub fn has_kind(&self, kind: AudioInputKind) -> bool {
        self.0.iter().any(|option| option.kind == kind)
    }

    /// Вид выбранного входа. Маршрут системного звука узнаётся по id даже тогда,
    /// когда его нет в текущем снимке списка; иначе вид берётся из списка.
    /// Не выбран или не найден — `Other`: про такой вход ничего не известно.
    pub fn kind_of(&self, selected_id: Option<&str>) -> AudioInputKind {
        let Some(id) = selected_id else {
            return AudioInputKind::Other;
        };
        if InputRoute::classify(id).captures_system_output() {
            return AudioInputKind::System;
        }
        self.find(id).map_or(AudioInputKind::Other, |option| option.kind)
    }

    /// Вход, который выбирает кнопка «Microphone»/«System». Порядок:
    /// 1. микрофон — конкретный источник Pulse (не серверный дефолт: дефолт
    ///    может уехать на монитор или другое устройство без ведома юзера);
    /// 2. дефолтный маршрут Pulse этого вида;
    /// 3. системный звук — WASAPI loopback;
    /// 4. первый вход этого вида.
    ///
    /// Входа этого вида нет — `None`: подставлять вход другого вида нельзя,
    /// кнопка «System» не должна молча включить микрофон.
    pub fn preferred(&self, kind: AudioInputKind) -> Option<&AudioInputOption> {
        let concrete_pulse_microphone = || {
            self.0.iter().find(|option| {
                option.kind == AudioInputKind::Microphone
                    && matches!(
                        InputRoute::classify(&option.id),
                        InputRoute::PulseSource | InputRoute::PulseMonitor
                    )
            })
        };
        let default_pulse = |id: &str| self.find(id);
        let loopback = || {
            self.0
                .iter()
                .find(|option| InputRoute::classify(&option.id) == InputRoute::CpalLoopback)
        };
        let first_of_kind = || self.0.iter().find(|option| option.kind == kind);

        match kind {
            AudioInputKind::Microphone => {
                concrete_pulse_microphone()
                    .or_else(|| default_pulse(PULSE_DEFAULT_SOURCE_ID))
                    .or_else(first_of_kind)
            }
            AudioInputKind::System => {
                default_pulse(PULSE_DEFAULT_MONITOR_ID)
                    .or_else(loopback)
                    .or_else(first_of_kind)
            }
            AudioInputKind::Other => first_of_kind(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AudioInputList,
        InputRoute,
        PULSE_DEFAULT_MONITOR_ID,
        PULSE_DEFAULT_SOURCE_ID,
    };
    use crate::audio::types::{
        AudioInputKind,
        AudioInputOption,
    };

    fn option(id: &str, kind: AudioInputKind) -> AudioInputOption {
        AudioInputOption {
            id: id.to_owned(),
            label: id.to_owned(),
            kind,
        }
    }

    #[test]
    fn routes_classify_by_id_scheme() {
        assert_eq!(
            InputRoute::classify(PULSE_DEFAULT_SOURCE_ID),
            InputRoute::PulseDefaultSource
        );
        assert_eq!(
            InputRoute::classify(PULSE_DEFAULT_MONITOR_ID),
            InputRoute::PulseMonitor
        );
        assert_eq!(
            InputRoute::classify("pulse::alsa_output.pci-0000_00_1f.3.analog-stereo.monitor"),
            InputRoute::PulseMonitor
        );
        assert_eq!(
            InputRoute::classify("pulse::alsa_input.usb-Focusrite"),
            InputRoute::PulseSource
        );
        assert_eq!(
            InputRoute::classify("cpal-loopback::@DEFAULT_OUTPUT@"),
            InputRoute::CpalLoopback
        );
        assert_eq!(
            InputRoute::classify("cpal::alsa:hw:CARD=USB,DEV=0"),
            InputRoute::CpalDevice { compat: false }
        );
        assert_eq!(
            InputRoute::classify("cpal::alsa:dsnoop:CARD=USB"),
            InputRoute::CpalDevice { compat: true }
        );
        assert_eq!(InputRoute::classify("mic::abc"), InputRoute::Custom);
        assert!(InputRoute::classify(PULSE_DEFAULT_MONITOR_ID).captures_system_output());
        assert!(!InputRoute::classify(PULSE_DEFAULT_SOURCE_ID).captures_system_output());
    }

    #[test]
    fn kind_of_recognises_system_route_missing_from_list() {
        let inputs = AudioInputList::new(vec![option("mic::a", AudioInputKind::Microphone)]);
        assert_eq!(
            inputs.kind_of(Some("cpal-loopback::@DEFAULT_OUTPUT@")),
            AudioInputKind::System
        );
        assert_eq!(inputs.kind_of(Some("mic::a")), AudioInputKind::Microphone);
        assert_eq!(inputs.kind_of(Some("mic::gone")), AudioInputKind::Other);
        assert_eq!(inputs.kind_of(None), AudioInputKind::Other);
    }

    #[test]
    fn microphone_prefers_concrete_pulse_source_over_server_default() {
        let inputs = AudioInputList::new(vec![
            option(PULSE_DEFAULT_SOURCE_ID, AudioInputKind::Microphone),
            option("pulse::alsa_input.usb-Focusrite", AudioInputKind::Microphone),
            option("cpal::alsa:hw:CARD=USB", AudioInputKind::Microphone),
        ]);
        assert_eq!(
            inputs.preferred(AudioInputKind::Microphone).unwrap().id,
            "pulse::alsa_input.usb-Focusrite"
        );
    }

    #[test]
    fn system_prefers_default_monitor_then_loopback() {
        let pulse = AudioInputList::new(vec![
            option("pulse::sink.monitor", AudioInputKind::System),
            option(PULSE_DEFAULT_MONITOR_ID, AudioInputKind::System),
        ]);
        assert_eq!(
            pulse.preferred(AudioInputKind::System).unwrap().id,
            PULSE_DEFAULT_MONITOR_ID
        );
        let windows = AudioInputList::new(vec![
            option("cpal::Stereo Mix", AudioInputKind::System),
            option("cpal-loopback::@DEFAULT_OUTPUT@", AudioInputKind::System),
        ]);
        assert_eq!(
            windows.preferred(AudioInputKind::System).unwrap().id,
            "cpal-loopback::@DEFAULT_OUTPUT@"
        );
    }

    /// REGRESSION: без входа нужного вида выбор падал на первый вход списка —
    /// кнопка «System» молча включала микрофон.
    #[test]
    fn missing_kind_selects_nothing() {
        let inputs = AudioInputList::new(vec![option("cpal::mic", AudioInputKind::Microphone)]);
        assert!(inputs.preferred(AudioInputKind::System).is_none());
    }
}
