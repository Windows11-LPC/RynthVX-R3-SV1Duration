use super::{preset::NotePreset, voice::Voice};
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub(super) const RATE: usize = 48_000;
pub(super) const RELEASE: usize = RATE * 120 / 1000;
static SOUNDS: [OnceLock<Vec<f32>>; 128] = [const { OnceLock::new() }; 128];
static REQUESTED: [AtomicBool; 128] = [const { AtomicBool::new(false) }; 128];

pub(super) fn get(pitch: u8) -> Option<&'static [f32]> {
    SOUNDS[usize::from(pitch)].get().map(Vec::as_slice)
}

pub(super) fn warm(pitches: impl Iterator<Item = u8>) -> Result<(), String> {
    static WORKER: OnceLock<Result<mpsc::Sender<u8>, String>> = OnceLock::new();
    let worker = WORKER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel();
            std::thread::Builder::new()
                .name("piano-preview-cache".into())
                .spawn(move || {
                    for pitch in receiver {
                        SOUNDS[usize::from(pitch)].get_or_init(|| render(pitch));
                    }
                })
                .map_err(|error| format!("Could not prepare piano preview: {error}"))?;
            Ok(sender)
        })
        .as_ref()
        .map_err(Clone::clone)?;
    for pitch in pitches {
        if !REQUESTED[usize::from(pitch)].swap(true, Ordering::AcqRel) {
            worker
                .send(pitch)
                .map_err(|_| "Piano preview worker stopped")?;
        }
    }
    Ok(())
}

fn render(pitch: u8) -> Vec<f32> {
    let preset = NotePreset::new(pitch, RATE as f64);
    let mut voice = Voice::strike(&preset, u32::from(pitch));
    let mut samples = Vec::with_capacity(preset.maximum_frames as usize);
    while voice.active() {
        if voice.age().is_multiple_of(256) {
            voice.prune_partials();
        }
        samples.push(voice.sample(96, 2640, (-6.907_755_f32 / RELEASE as f32).exp()));
    }
    samples
}
