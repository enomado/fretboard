//! Output: the monitor stream (hear what is being captured) and the one-shot test
//! note.

use std::sync::atomic::{
    AtomicU32,
    Ordering,
};
use std::sync::{
    Arc,
    Mutex,
};
use std::thread;
use std::time::{
    Duration,
    Instant,
};

use cpal::traits::{
    DeviceTrait,
    HostTrait,
    StreamTrait,
};
use ringbuf::traits::Consumer;

use super::devices::preferred_low_latency_buffer;
use super::{
    SampleConsumer,
    report_stream_error,
};
use crate::audio::core::{
    AnalysisPipeline,
    PipelineLinks,
    SharedState,
};
use crate::audio::sample_rate::SampleRate;
use crate::audio::types::AnalysisSettings;
use crate::core_types::pitch::{
    Midi,
    PNote,
};

const TEST_TONE_GAIN: f32 = 0.28;
const TEST_TONE_DURATION: Duration = Duration::from_millis(1_600);

pub(super) fn build_monitor_output(
    input_rate: SampleRate,
    mut cons: SampleConsumer,
    monitor_gain: Arc<AtomicU32>,
) -> Result<(cpal::Stream, SampleRate), String> {
    // cpal меряет частоту голым `u32` — раскрываем на границе.
    let input_rate = input_rate.0;
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "No output device".to_owned())?;

    // Ищем output-config, поддерживающий ровно наш input rate — тогда
    // никакого ресемпла: step = 1.0, линейная интерполяция вырождается.
    let matching = device
        .supported_output_configs()
        .map_err(|e| format!("Output configs error: {e}"))?
        .find(|c| {
            c.sample_format() == cpal::SampleFormat::F32
                && c.min_sample_rate() <= input_rate
                && c.max_sample_rate() >= input_rate
        });

    let (config, actual_rate) = match matching {
        Some(c) => {
            let mut config = c.with_sample_rate(input_rate).config();
            config.buffer_size = preferred_low_latency_buffer(c.buffer_size());
            (config, input_rate)
        }
        None => {
            let default = device
                .default_output_config()
                .map_err(|e| format!("Default output config: {e}"))?;
            let mut config = default.config();
            config.buffer_size = preferred_low_latency_buffer(default.buffer_size());
            (config, default.sample_rate())
        }
    };

    let channels = usize::from(config.channels);
    // Линейная интерполяция: если input_rate == actual_rate, step = 1.0 и
    // мы читаем ровно по одному сэмплу на фрейм, без сглаживания.
    let step = input_rate as f32 / actual_rate.max(1) as f32;
    let mut a: f32 = 0.0;
    let mut b: f32 = 0.0;
    let mut phase: f32 = 0.0;

    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _| {
                let gain = f32::from_bits(monitor_gain.load(Ordering::Relaxed)).clamp(0.0, 1.0);
                for frame in data.chunks_mut(channels) {
                    while phase >= 1.0 {
                        a = b;
                        b = cons.try_pop().unwrap_or(a);
                        phase -= 1.0;
                    }
                    let t = phase.clamp(0.0, 1.0);
                    let sample = (a + (b - a) * t) * gain;
                    phase += step;
                    for out in frame {
                        *out = sample;
                    }
                }
            },
            |err| report_stream_error("Monitor output", &err),
            None,
        )
        .map_err(|e| format!("Failed to build monitor output: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Failed to start monitor output: {e}"))?;
    Ok((stream, SampleRate(actual_rate)))
}

/// Частота, на которой синтезируем, если устройство её поддерживает.
const SYNTH_OUTPUT_RATE: u32 = 48_000;

/// Дефолтный выход для звука, который мы синтезируем сами (дрон, тест-нота): первый f32-конфиг,
/// [`SYNTH_OUTPUT_RATE`] или ближайшая поддерживаемая частота, низколатентный буфер.
///
/// В отличие от монитора ([`build_monitor_output`]), синтезу всё равно, на какой частоте
/// играть, — он считает от `config.sample_rate`, — поэтому подгонки под вход тут нет.
/// `purpose` — для текста ошибки в статусе.
pub(super) fn synth_output(purpose: &str) -> Result<(cpal::Device, cpal::StreamConfig), String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| format!("No output device for {purpose}"))?;
    let output_config = device
        .supported_output_configs()
        .map_err(|e| format!("Output configs error ({purpose}): {e}"))?
        .find(|config| config.sample_format() == cpal::SampleFormat::F32)
        .ok_or_else(|| format!("No f32 output config for {purpose}"))?;
    let output_rate =
        SYNTH_OUTPUT_RATE.clamp(output_config.min_sample_rate(), output_config.max_sample_rate());
    let mut config = output_config.with_sample_rate(output_rate).config();
    config.buffer_size = preferred_low_latency_buffer(output_config.buffer_size());
    Ok((device, config))
}

pub(super) fn play_test_note_thread(
    midi: PNote,
    shared: Arc<Mutex<SharedState>>,
    settings: Arc<Mutex<AnalysisSettings>>,
    input_level: Arc<AtomicU32>,
) -> Result<(), String> {
    let (device, config) = synth_output("test note")?;
    let sample_rate = SampleRate(config.sample_rate);
    let channels = usize::from(config.channels);
    // Тест-нота звучит по текущему камертону, чтобы совпадать с анализом.
    let reference_hz = settings.lock().unwrap().concert_pitch_hz;
    let frequency = Midi::from(midi).to_hz(reference_hz).0;
    let total_samples = sample_rate.samples_in(TEST_TONE_DURATION);
    let samples = Arc::new(test_tone_samples(frequency, sample_rate, total_samples));
    let playback_samples = samples.clone();
    let playback_index = Arc::new(AtomicU32::new(0));
    let playback_position = playback_index.clone();

    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _| {
                for frame in data.chunks_mut(channels) {
                    let index = playback_position.fetch_add(1, Ordering::Relaxed) as usize;
                    let sample = playback_samples.get(index).copied().unwrap_or(0.0);
                    for out in frame {
                        *out = sample;
                    }
                }
            },
            |err| report_stream_error("Test note output", &err),
            None,
        )
        .map_err(|e| format!("Failed to build test note output: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Failed to start test note output: {e}"))?;

    // Тест-нота идёт в анализ мимо ручки «Mic gain»: свой гейн 1.0, остальные связи — движка.
    let links = PipelineLinks {
        shared,
        settings,
        input_gain: Arc::new(AtomicU32::new(1.0f32.to_bits())),
        input_level,
    };
    let mut pipeline = AnalysisPipeline::new(sample_rate);
    let chunk_len = sample_rate.samples_in(Duration::from_millis(20)).max(1);
    for chunk in samples.chunks(chunk_len) {
        pipeline.push_samples(chunk.iter().copied(), Instant::now(), &links);
        thread::sleep(sample_rate.duration_of(chunk.len()));
    }

    thread::sleep(Duration::from_millis(120));
    drop(stream);
    Ok(())
}

fn test_tone_samples(frequency: f32, sample_rate: SampleRate, len: usize) -> Vec<f32> {
    let sr = sample_rate.hz();
    (0..len)
        .map(|i| {
            let t = i as f32 / sr;
            let attack = (i as f32 / (sr * 0.025)).clamp(0.0, 1.0);
            let release = ((len.saturating_sub(i) as f32) / (sr * 0.08)).clamp(0.0, 1.0);
            let envelope = attack.min(release);
            let phase = std::f32::consts::TAU * frequency * t;
            let sample = 0.55 * phase.sin() + 0.18 * (phase * 2.0).sin() + 0.07 * (phase * 3.0).sin();
            sample * envelope * TEST_TONE_GAIN
        })
        .collect()
}
