mod archive;
mod archive_cache;
mod catalog;
mod archive_file;
mod auxiliary;
mod optional_performance;
mod performance;
pub(super) mod rewrite;
mod attention;
mod microphone;
mod room_response;
pub(super) mod room_stream;
mod wave_stream;
mod stream;
mod wave_replacement;
mod ensemble;
mod completion;
mod compute;
mod conditional;
mod activation;
mod linear;
mod convolution;
mod fourier;
mod kernels;
mod metadata;
mod manifest;
mod padding;
mod program;
mod protocol;
mod features;
mod naturalness;
mod oscillators;
mod program_lifetime;
mod model_cache;
mod random;
mod render;
mod resonance;
pub(super) mod score;
mod tensor;
mod vocabulary;

pub(super) use catalog::scan;
pub(super) use ensemble::{preview_pitch, display_notes};
pub(super) use wave_replacement::open_waveform;
pub(super) use ensemble::{EnsembleStream, PreparedGroup, prepare_group, start_window};
pub(super) use render::{PartialPlan, block_hashes, partial_eval_window};
pub(super) use microphone::Microphones;
type Result<T> = std::result::Result<T, String>;
fn fail<T>(message: &str) -> Result<T> {
    Err(message.into())
}
fn hex(s: &str) -> Vec<u8> {
    s.as_bytes()
        .as_chunks::<2>().0.iter()
        .map(|v| u8::from_str_radix(std::str::from_utf8(v).unwrap(), 16).unwrap())
        .collect()
}
fn id(s: &str) -> [u8; 16] {
    hex(s).try_into().unwrap()
}
fn u16at(b: &[u8], a: usize) -> u16 {
    u16::from_le_bytes(b[a..a + 2].try_into().unwrap())
}
fn u32at(b: &[u8], a: usize) -> u32 {
    u32::from_le_bytes(b[a..a + 4].try_into().unwrap())
}
fn u64at(b: &[u8], a: usize) -> u64 {
    u64::from_le_bytes(b[a..a + 8].try_into().unwrap())
}
