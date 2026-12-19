use super::{
    Retired, SharedSource,
    controls::{Controls, DeviceState},
    sampler::{MixSampler, MixState},
};
use crate::synthesis::audio::{PianoControl, PlaybackSource, live::LIVE_SAMPLE_RATE, piano::PianoSynth};
use cpal::{FromSample, SizedSample, traits::DeviceTrait};
use std::sync::{
    Arc,
    atomic::Ordering,
    mpsc::SyncSender,
};

struct CallbackState {
    cached_session_ptr: usize,
    cached_audio_seq: u64,
    cached_audio: Option<Arc<PlaybackSource>>,
    mix: MixState,
    smoothed_gain: Option<f32>,
    last_stereo: [f32; 2],
    fade_in: f32,
    was_active: bool,
    expected_cursor: Option<u64>,
}

impl Default for CallbackState {
    fn default() -> Self {
        Self {
            cached_session_ptr: 0,
            cached_audio_seq: u64::MAX,
            cached_audio: None,
            mix: MixState::default(),
            smoothed_gain: None,
            last_stereo: [0.0; 2],
            fade_in: 0.0,
            was_active: false,
            expected_cursor: None,
        }
    }
}

pub(super) fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    source: Arc<SharedSource>,
    state: Arc<DeviceState>,
    piano: PianoControl,
    drop_tx: SyncSender<Retired>,
) -> Result<cpal::Stream, cpal::Error> {
    let failed = state.clone();
    let channels = usize::from(config.channels);
    let sample_rate = config.sample_rate as f32;
    let step = f64::from(LIVE_SAMPLE_RATE) / f64::from(config.sample_rate);
    let gain_coeff = 1.0 - (-1.0 / (0.005 * sample_rate)).exp();
    let attack_step = 1.0 / (0.003 * sample_rate).max(1.0);
    let decay_factor = (-1.0 / (0.0025 * sample_rate)).exp();
    let mut piano = PianoSynth::new(config.sample_rate, piano);
    let mut loop_range = None;
    let mut cb = CallbackState::default();
    device.build_output_stream(
        config,
        move |output: &mut [T], _| {
            if state.failure.load(Ordering::Acquire) != 0 {
                output.fill(T::EQUILIBRIUM);
                return;
            }
            piano.begin_buffer();

            let mut session = None;
            for _ in 0..64 {
                if let Ok(guard) = source.try_lock() {
                    session = guard.as_ref().map(Arc::clone);
                    break;
                }
                std::hint::spin_loop();
            }

            if let Some(active_session) = &session {
                let session_ptr = Arc::as_ptr(active_session) as usize;
                let seq = active_session.audio_seq.load(Ordering::Acquire);
                if cb.cached_session_ptr != session_ptr || cb.cached_audio_seq != seq || cb.cached_audio.is_none() {
                    for _ in 0..64 {
                        if let Ok(guard) = active_session.audio.try_lock() {
                            let fresh = Arc::clone(&guard);
                            if let Some(old) = cb.cached_audio.replace(fresh) {
                                let _ = drop_tx.try_send(Retired::Source(old));
                            }
                            cb.cached_session_ptr = session_ptr;
                            cb.cached_audio_seq = seq;
                            break;
                        }
                        std::hint::spin_loop();
                    }
                }
                cb.mix.reset_session(session_ptr, &drop_tx);
            } else {
                if let Some(old) = cb.cached_audio.take() {
                    let _ = drop_tx.try_send(Retired::Source(old));
                }
                cb.cached_session_ptr = 0;
                cb.cached_audio_seq = u64::MAX;
                cb.mix.reset_session(0, &drop_tx);
            }

            let active_session = session.as_ref().filter(|s| {
                let playing = s.controls.playing.load(Ordering::Acquire);
                if !playing {
                    s.controls.buffering.store(false, Ordering::Release);
                }
                playing
            });
            let controls = active_session.map(|s| &s.controls);
            let start = controls.map_or(0, |c| c.position.load(Ordering::Acquire));
            let mut cursor = Controls::frame(start);
            if let Some(controls) = controls {
                controls.looping.update_frames(config.sample_rate, &mut loop_range);
                if let Some(range) = loop_range {
                    cursor = range.wrap(cursor);
                }
                if cb.expected_cursor.is_some_and(|exp| exp != cursor) {
                    cb.was_active = false;
                    cb.fade_in = 0.0;
                }
            } else {
                cb.expected_cursor = None;
            }
            let target_gain = controls.map_or(1.0, |c| f32::from_bits(c.gain.load(Ordering::Relaxed)));
            let smoothed_gain = cb.smoothed_gain.get_or_insert(target_gain);
            let mut buffering = false;
            let buffer_frames = output.len() / channels;
            let buf_start = (cursor as f64 * step).floor() as usize;
            let buf_end = ((cursor + buffer_frames as u64) as f64 * step).ceil() as usize + 2;
            let mut project_active = controls.is_some() && cb.cached_audio.is_some();
            let mut sampler = active_session
                .and(cb.cached_audio.as_deref())
                .map(|audio| MixSampler::new(audio, &mut cb.mix, &drop_tx, buf_start, buf_end, gain_coeff));

            for frame in output.chunks_exact_mut(channels) {
                *smoothed_gain += (target_gain - *smoothed_gain) * gain_coeff;
                let mut stereo = [0.0; 2];
                if project_active
                    && let (Some(controls), Some(sampler)) = (controls, sampler.as_mut())
                {
                    if (loop_range.is_none() && cursor >= controls.device_frames())
                        || !controls.playing.load(Ordering::Acquire)
                        || controls.position.load(Ordering::Acquire) != start
                    {
                        project_active = false;
                    } else if let Some(sample) = sampler.sample(cursor as f64 * step) {
                        if !cb.was_active {
                            cb.was_active = true;
                            cb.fade_in = 0.0;
                        }
                        cb.fade_in = (cb.fade_in + attack_step).min(1.0);
                        stereo = [sample[0] * cb.fade_in, sample[1] * cb.fade_in];
                        cb.last_stereo = stereo;
                        cursor += 1;
                        if let Some(range) = loop_range {
                            cursor = range.wrap(cursor);
                        }
                    } else {
                        buffering = true;
                        project_active = false;
                    }
                }
                if !project_active {
                    cb.was_active = false;
                    cb.fade_in = 0.0;
                    cb.last_stereo[0] *= decay_factor;
                    cb.last_stereo[1] *= decay_factor;
                    if cb.last_stereo[0].abs() + cb.last_stereo[1].abs() < 1e-6 {
                        cb.last_stereo = [0.0; 2];
                    }
                    stereo = cb.last_stereo;
                }
                let audition = piano.sample();
                for (channel, sample) in frame.iter_mut().enumerate() {
                    let value = match (channels, channel) {
                        (1, _) => (stereo[0] * 0.5 + stereo[1] * 0.5) * *smoothed_gain + audition,
                        (_, 0 | 1) => stereo[channel] * *smoothed_gain + audition,
                        _ => 0.0,
                    };
                    *sample = T::from_sample(value.clamp(-1.0, 1.0));
                }
            }

            if project_active {
                cb.expected_cursor = Some(cursor);
            } else {
                cb.expected_cursor = None;
            }

            if let Some(controls) = controls
                && controls
                    .position
                    .compare_exchange(
                        start,
                        Controls::advanced(start, cursor),
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    )
                    .is_ok()
            {
                controls.buffering.store(
                    buffering && controls.playing.load(Ordering::Acquire),
                    Ordering::Release,
                );
            }
            if let Some(s) = session {
                let _ = drop_tx.try_send(Retired::Session(s));
            }
        },
        move |error| {
            use cpal::ErrorKind;
            let code = match error.kind() {
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => return,
                ErrorKind::Xrun => {
                    failed.underruns.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => 1,
                ErrorKind::StreamInvalidated => 2,
                ErrorKind::UnsupportedConfig | ErrorKind::UnsupportedOperation => 3,
                ErrorKind::ResourceExhausted => 4,
                _ => 5,
            };
            failed.failure.store(code, Ordering::Release);
        },
        Some(std::time::Duration::from_secs(3)),
    )
}
