use super::AudioAsset;
use crate::synthesis::{
    audio::{ChannelLayout, RenderedAudio, conversion},
    rendered::Waveform,
};
use std::{fs::File, path::Path, sync::Arc};
use symphonia::core::{
    codecs::audio::AudioDecoderOptions,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
};

pub(crate) fn load(path: &Path) -> Result<AudioAsset, String> {
    let file = File::open(path).map_err(|e| format!("Could not open audio file: {e}"))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(extension);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .map_err(|e| e.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("The file contains no decodable audio")?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("Audio codec information is missing")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let mut spec = None;
    let mut samples = Vec::<f32>::new();
    while let Some(packet) = format.next_packet().map_err(|e| e.to_string())? {
        if packet.track_id != id {
            continue;
        }
        let audio = decoder
            .decode(&packet)
            .map_err(|e| format!("Decoding failed: {e}"))?;
        if audio.samples_interleaved() == 0 {
            continue;
        }
        if spec.as_ref().is_some_and(|s| s != audio.spec()) {
            return Err("Audio that changes sample rate or channel count mid-file is unsupported".into());
        }
        if !(1..=2).contains(&audio.spec().channels().count()) {
            return Err("Only mono and stereo audio are currently supported".into());
        }
        spec = Some(audio.spec().clone());
        let count = audio.samples_interleaved();
        let start = samples.len();
        let end = start
            .checked_add(count)
            .filter(|n| *n <= 512 * 1024 * 1024)
            .ok_or("Decoded audio exceeds 2 GiB; split the file before importing")?;
        samples
            .try_reserve(count)
            .map_err(|e| format!("Insufficient audio memory: {e}"))?;
        samples.resize(end, 0.0);
        audio.copy_to_slice_interleaved(&mut samples[start..]);
    }
    let spec = spec.ok_or("The audio file is empty")?;
    let layout = if spec.channels().count() == 1 {
        ChannelLayout::Mono
    } else {
        ChannelLayout::Stereo
    };
    let source =
        RenderedAudio::new(spec.rate(), 0.0, layout, samples).map_err(|e| e.to_string())?;
    let audio = Arc::new(if source.sample_rate() == 48_000 {
        source
    } else {
        let converted = conversion::convert(&source, 48_000, layout).map_err(|e| e.to_string())?;
        drop(source);
        converted
    });
    let waveforms = (0..layout.channels())
        .map(|c| Waveform::new_channel(&audio, c))
        .collect();
    Ok(AudioAsset { audio, waveforms })
}
