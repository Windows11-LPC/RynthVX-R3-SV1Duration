type GruKey = ([u8; 16], bool);

type ConditionalKey = ([u8; 16], u8, u16, bool);

use super::{conditional::Conditional, convolution, kernels::Gru, tensor::Tensor};
use std::{
    collections::{HashMap, VecDeque},
    hash::Hasher,
    sync::{Arc, Mutex},
};
use xxhash_rust::xxh3::Xxh3;

const STAGE_CACHE_CAPACITY: usize = 32;

/// Immutable model data shared by every stream and ensemble member using an archive.
#[derive(Default)]
pub(super) struct ModelCache {
    pub tensors: Mutex<HashMap<([u8; 16], u8), Tensor>>,
    pub conditional: Mutex<HashMap<ConditionalKey, Arc<Conditional>>>,
    pub gru: Mutex<HashMap<GruKey, Arc<Gru>>>,
    pub forward_convolution: Mutex<HashMap<convolution::Key, Arc<convolution::Forward>>>,
    pub transpose_convolution: Mutex<HashMap<convolution::Key, Arc<convolution::Transpose>>>,
    stage_outputs: Mutex<(VecDeque<u64>, HashMap<u64, Tensor>)>,
}

impl ModelCache {
    pub fn stage_key(stage: &str, inputs: &[(u32, &Tensor)]) -> u64 {
        let mut h = Xxh3::new();
        h.write(stage.as_bytes());
        h.write_u8(u8::from(crate::synthesis::execution::zero_gru_weights()));
        h.write_usize(inputs.len());
        for &(tag, t) in inputs {
            h.write_u32(tag);
            h.write_usize(t.shape.len());
            for &dim in &t.shape {
                h.write_usize(dim);
            }
            h.write_isize(t.offset);
            for &stride in &t.strides {
                h.write_isize(stride);
            }
            h.write_usize(t.data.len());
            for &v in t.data.iter() {
                h.write_u32(v.to_bits());
            }
            h.write_u8(u8::from(t.imag.is_some()));
            if let Some(imag) = &t.imag {
                h.write_usize(imag.len());
                for &v in imag.iter() {
                    h.write_u32(v.to_bits());
                }
            }
        }
        h.finish()
    }

    pub fn get_stage(&self, key: u64) -> Option<Tensor> {
        self.stage_outputs
            .lock()
            .ok()
            .and_then(|guard| guard.1.get(&key).cloned())
    }

    pub fn put_stage(&self, key: u64, value: Tensor) {
        let Ok(mut guard) = self.stage_outputs.lock() else {
            return;
        };
        if guard.1.contains_key(&key) {
            return;
        }
        if guard.0.len() >= STAGE_CACHE_CAPACITY
            && let Some(evict) = guard.0.pop_front()
        {
            guard.1.remove(&evict);
        }
        guard.0.push_back(key);
        guard.1.insert(key, value);
    }
}
