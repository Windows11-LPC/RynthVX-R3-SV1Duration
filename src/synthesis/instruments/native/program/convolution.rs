use super::super::{
    Result,
    convolution::{Forward, Key, Transpose},
    model_cache::ModelCache,
    program::{Node, Program},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

impl Program {
    fn prepare_convolution<T>(
        &self,
        module: &Node,
        shared: impl Fn(&ModelCache) -> &Mutex<HashMap<Key, Arc<T>>>,
        build: impl FnOnce(Key, &[f32], Option<&[f32]>) -> Result<T>,
    ) -> Result<Arc<T>> {
        let key = Key::read(module)?;
        if let Some(cached) = shared(&self.archive.model_cache)
            .lock()
            .map_err(|_| "Instrument convolution cache unavailable")?
            .get(&key)
            .cloned()
        {
            return Ok(cached);
        }
        let weights = self.decode_tensor_data(key.weights, key.dtype)?;
        let bias = key
            .bias
            .map(|id| self.decode_tensor_data(id, 2))
            .transpose()?;
        let prepared = Arc::new(build(key.clone(), &weights, bias.as_deref())?);
        Ok(shared(&self.archive.model_cache)
            .lock()
            .map_err(|_| "Instrument convolution cache unavailable")?
            .entry(key)
            .or_insert(prepared)
            .clone())
    }

    pub(in super::super) fn forward_convolution(
        &mut self,
        index: usize,
        module: &Node,
    ) -> Result<Arc<Forward>> {
        if let Some(prepared) = self.forward_convolution.get(&index) {
            return Ok(prepared.clone());
        }
        let prepared =
            self.prepare_convolution(module, |cache| &cache.forward_convolution, Forward::new)?;
        self.forward_convolution.insert(index, prepared.clone());
        Ok(prepared)
    }

    pub(in super::super) fn transpose_convolution(
        &mut self,
        index: usize,
        module: &Node,
    ) -> Result<Arc<Transpose>> {
        if let Some(prepared) = self.transpose_convolution.get(&index) {
            return Ok(prepared.clone());
        }
        let prepared =
            self.prepare_convolution(module, |cache| &cache.transpose_convolution, Transpose::new)?;
        self.transpose_convolution.insert(index, prepared.clone());
        Ok(prepared)
    }
}
