const MAX_POOL_BYTES: usize = 24 * 1024 * 1024;
const MIN_POOL_ELEMS: usize = 4096;

#[derive(Default)]
pub(crate) struct Pool {
    free: Vec<Vec<f32>>,
    bytes: usize,
}

impl Pool {
    pub fn take(&mut self, min_elems: usize) -> Vec<f32> {
        let mut best: Option<(usize, usize)> = None;
        for (idx, v) in self.free.iter().enumerate() {
            let cap = v.capacity();
            if cap >= min_elems && best.is_none_or(|(_, best_cap)| cap < best_cap) {
                best = Some((idx, cap));
            }
        }
        if let Some((idx, cap)) = best {
            let mut v = self.free.swap_remove(idx);
            self.bytes -= cap * std::mem::size_of::<f32>();
            v.clear();
            return v;
        }
        Vec::with_capacity(min_elems)
    }

    pub fn recycle(&mut self, mut v: Vec<f32>) {
        let cap = v.capacity();
        let vec_bytes = cap * std::mem::size_of::<f32>();
        if cap < MIN_POOL_ELEMS || vec_bytes > MAX_POOL_BYTES {
            return;
        }
        v.clear();
        while self.bytes + vec_bytes > MAX_POOL_BYTES {
            let Some((idx, _)) = self
                .free
                .iter()
                .enumerate()
                .min_by_key(|(_, buf)| buf.capacity())
            else {
                return;
            };
            if self.free[idx].capacity() >= cap {
                return;
            }
            let evicted = self.free.swap_remove(idx);
            self.bytes -= evicted.capacity() * std::mem::size_of::<f32>();
        }
        self.bytes += vec_bytes;
        self.free.push(v);
    }
}
