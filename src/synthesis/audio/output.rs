//! Output device selection: audio system (host), device, sample rate, buffer size and monitor gain.

use super::AudioError;
use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};

/// Buffer sizes offered in settings, filtered by what the device accepts.
pub const BUFFER_SIZES: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];
/// Buffer size used when the user has not picked one.
pub const AUTO_BUFFER: u32 = 1024;
const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputSettings {
    /// Audio system name (`cpal::HostId::name`); empty for the platform default.
    pub host: String,
    /// Persisted `cpal::DeviceId`; empty for the system default output device.
    pub device: String,
    /// Output sample rate in Hz; 0 for the device default.
    pub sample_rate: u32,
    /// Output buffer size in frames; 0 for automatic.
    pub buffer_frames: u32,
    /// Master monitor gain in decibels.
    pub gain_db: f32,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self { host: String::new(), device: String::new(), sample_rate: 0, buffer_frames: 0, gain_db: 0.0 }
    }
}

impl OutputSettings {
    pub const MIN_GAIN_DB: f32 = -36.0;
    pub const MAX_GAIN_DB: f32 = 12.0;

    pub fn linear_gain(&self) -> f32 {
        if !self.gain_db.is_finite() {
            return 1.0;
        }
        10f32.powf(self.gain_db.clamp(Self::MIN_GAIN_DB, Self::MAX_GAIN_DB) / 20.0)
    }

    /// True when switching from `self` to `other` needs a new output stream.
    pub fn reopens(&self, other: &Self) -> bool {
        self.host != other.host
            || self.device != other.device
            || self.sample_rate != other.sample_rate
            || self.buffer_frames != other.buffer_frames
    }
}

#[derive(Clone)]
pub struct DeviceEntry {
    pub id: String,
    pub name: String,
}

/// What the selected output device supports.
#[derive(Clone)]
pub struct Capabilities {
    pub default_rate: u32,
    pub rates: Vec<u32>,
    /// Inclusive buffer size range in frames, when the device reports one.
    pub buffer: Option<(u32, u32)>,
}

/// Names of the audio systems available on this machine; the first is the default.
pub fn hosts() -> Vec<&'static str> {
    let default = cpal::default_host().id();
    let mut hosts: Vec<_> = cpal::available_hosts().into_iter().filter(|id| *id != default).collect();
    hosts.insert(0, default);
    hosts.into_iter().map(|id| id.name()).collect()
}

fn host(name: &str) -> Result<cpal::Host, AudioError> {
    if name.is_empty() {
        return Ok(cpal::default_host());
    }
    let id = cpal::available_hosts()
        .into_iter()
        .find(|id| id.name() == name)
        .ok_or_else(|| AudioError::Device(format!("Audio system {name} is not available")))?;
    cpal::host_from_id(id).map_err(|error| AudioError::Device(format!("Cannot open {name}: {error}")))
}

pub fn output_devices(host_name: &str) -> Result<Vec<DeviceEntry>, AudioError> {
    let host = host(host_name)?;
    let devices = host
        .output_devices()
        .map_err(|error| AudioError::Device(format!("Cannot list output devices: {error}")))?;
    Ok(devices
        .filter_map(|device| {
            let id = device.id().ok()?.to_string();
            let name = device.description().map(|d| d.name().to_owned()).unwrap_or_else(|_| id.clone());
            Some(DeviceEntry { id, name })
        })
        .collect())
}

/// The configured device, or the system default when it is unset or no longer connected.
pub(crate) fn device(settings: &OutputSettings) -> Result<cpal::Device, AudioError> {
    let host = host(&settings.host)?;
    let chosen = (!settings.device.is_empty())
        .then(|| settings.device.parse::<cpal::DeviceId>().ok())
        .flatten()
        .and_then(|id| host.device_by_id(&id));
    chosen
        .or_else(|| host.default_output_device())
        .ok_or_else(|| AudioError::Device("No output device is available".into()))
}

pub fn capabilities(settings: &OutputSettings) -> Result<Capabilities, AudioError> {
    let device = device(settings)?;
    let default = device
        .default_output_config()
        .map_err(|error| AudioError::Device(format!("Cannot query output configuration: {error}")))?;
    let ranges: Vec<_> = device
        .supported_output_configs()
        .map_err(|error| AudioError::Device(format!("Cannot query output configurations: {error}")))?
        .filter(|range| supported_format(range.sample_format()))
        .collect();
    let mut rates: Vec<u32> = RATES
        .into_iter()
        .chain([default.sample_rate()])
        .filter(|rate| ranges.iter().any(|r| (r.min_sample_rate()..=r.max_sample_rate()).contains(rate)))
        .collect();
    rates.sort_unstable();
    rates.dedup();
    let buffer = match *default.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } if min < max => Some((min, max)),
        cpal::SupportedBufferSize::Range { .. } | cpal::SupportedBufferSize::Unknown => None,
    };
    Ok(Capabilities { default_rate: default.sample_rate(), rates, buffer })
}

pub(crate) fn supported_format(format: cpal::SampleFormat) -> bool {
    matches!(format, cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::U16)
}

/// The stream configuration for `settings`.
pub(crate) fn stream_config(
    device: &cpal::Device,
    settings: &OutputSettings,
) -> Result<cpal::SupportedStreamConfig, AudioError> {
    let default = device
        .default_output_config()
        .map_err(|error| AudioError::Device(format!("Cannot query output configuration: {error}")))?;
    if settings.sample_rate == 0 || settings.sample_rate == default.sample_rate() {
        Ok(default)
    } else {
        let mut ranges: Vec<_> = device
            .supported_output_configs()
            .map_err(|error| AudioError::Device(format!("Cannot query output configurations: {error}")))?
            .filter(|range| supported_format(range.sample_format()))
            .collect();
        // Prefer the default's channel count and sample format.
        ranges.sort_by_key(|range| {
            (range.channels() != default.channels(), range.sample_format() != default.sample_format())
        });
        ranges
            .into_iter()
            .find_map(|range| range.try_with_sample_rate(settings.sample_rate))
            .ok_or_else(|| AudioError::Device(format!("The output device does not support {} Hz", settings.sample_rate)))
    }
}

/// The buffer size to request: the user's choice, else [`AUTO_BUFFER`], clamped to the device range.
pub(crate) fn buffer_size(supported: &cpal::SupportedBufferSize, settings: &OutputSettings) -> cpal::BufferSize {
    match *supported {
        cpal::SupportedBufferSize::Range { min, max } if min < max => {
            let wanted = if settings.buffer_frames == 0 { AUTO_BUFFER } else { settings.buffer_frames };
            let frames = wanted.clamp(min, max);
            if settings.buffer_frames == 0 && frames <= min {
                cpal::BufferSize::Default
            } else {
                cpal::BufferSize::Fixed(frames)
            }
        }
        cpal::SupportedBufferSize::Range { .. } | cpal::SupportedBufferSize::Unknown
            if settings.buffer_frames > 0 =>
        {
            cpal::BufferSize::Fixed(settings.buffer_frames)
        }
        cpal::SupportedBufferSize::Range { .. } | cpal::SupportedBufferSize::Unknown => {
            cpal::BufferSize::Default
        }
    }
}
