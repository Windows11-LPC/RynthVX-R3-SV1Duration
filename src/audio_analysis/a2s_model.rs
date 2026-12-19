use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::synthesis::{
    inference::{
        ModelRuntime, Sequence, UnaryOperator,
        affine::Affine,
        matrix::MatrixError,
        ops::{embedding::Embedding, range_normalizer::RangeNormalizer, softmax, standard_normalizer::StandardNormalizer},
        recurrent::{Gru, GruState},
    },
    voice::{PhoneSet, PreparedModule, PreparedTree, VoiceError},
};

const ROOT_AUDIO2SCORE_CHILDREN: usize = 16;

/// Parsed `audio2score-b.bin` prefix trie encoding singing-pitch transition statistics.
#[derive(Clone)]
pub struct IntervalTrie {
    data: Vec<u8>,
}

impl IntervalTrie {
    pub fn load(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| format!("Failed to read audio2score-b.bin: {e}"))?;
        if data.is_empty() {
            return Err("audio2score-b.bin is empty".into());
        }
        Ok(Self { data })
    }

    /// Queries `audio2score-b.bin` interval sequence log-probability `(prob + 1e-10).ln()`.
    pub fn query_interval_log_prob(&self, keys: &[u8]) -> f64 {
        if keys.is_empty() {
            return 0.0;
        }
        let prob = self.query_prob_at(Some(0), keys, 0);
        (prob as f64 + 1.0e-10_f64).ln()
    }

    fn query_prob_at(&self, off: Option<usize>, keys: &[u8], idx: usize) -> f32 {
        let Some(node_off) = off else {
            let root_cnt = self.parse_node(0).map(|n| n.1).unwrap_or(1).max(1);
            return 1.0_f32 / root_cnt as f32;
        };
        let Some((_cnt, node_count, extra, _)) = self.parse_node(node_off) else {
            return 1.0e-6;
        };
        let denom = node_count.max(1) as f32;
        if keys.len() == 1 {
            return if let Some(child_off) = self.find_child(node_off, keys[0]) {
                let child_cnt = self.parse_node(child_off).map(|n| n.1).unwrap_or(0);
                child_cnt as f32 / denom
            } else {
                1.0_f32 / denom
            };
        }

        let child_off = self.find_child(node_off, keys[idx]);
        if idx + 1 < keys.len() {
            if child_off.is_some() {
                self.query_prob_at(child_off, keys, idx + 1)
            } else {
                self.query_prob_at(Some(0), &keys[1..], 0)
            }
        } else {
            let child_cnt = child_off
                .and_then(|c| self.parse_node(c))
                .map(|n| n.1)
                .unwrap_or(0) as f32;
            let backoff_w = extra as f32 + 40.0_f32;
            let p_backoff = self.query_prob_at(Some(0), &keys[1..], 0);
            (backoff_w * p_backoff + child_cnt) / (node_count as f32 + backoff_w)
        }
    }

    /// Parses `(num_children, node_count, extra_types, entries_start)` from a compact trie node header.
    fn parse_node(&self, off: usize) -> Option<(u8, u32, u8, usize)> {
        let cnt = *self.data.get(off)?;
        if cnt < 5 {
            let count = u16::from_le_bytes([
                *self.data.get(off + 1).unwrap_or(&0),
                *self.data.get(off + 2).unwrap_or(&0),
            ]) as u32;
            let extra = if cnt == 0 {
                0
            } else {
                *self.data.get(off + 3).unwrap_or(&0)
            };
            Some((cnt, count, extra, off + 4))
        } else {
            let count = u32::from_le_bytes([
                *self.data.get(off + 1).unwrap_or(&0),
                *self.data.get(off + 2).unwrap_or(&0),
                *self.data.get(off + 3).unwrap_or(&0),
                *self.data.get(off + 4).unwrap_or(&0),
            ]);
            let extra = *self.data.get(off + 5).unwrap_or(&0);
            Some((cnt, count, extra, off + 6))
        }
    }

    fn find_child(&self, off: usize, target_key: u8) -> Option<usize> {
        let (cnt, _, _, entries_start) = self.parse_node(off)?;
        let cnt = cnt as usize;
        if cnt == 0 || entries_start + cnt * 5 > self.data.len() {
            return None;
        }
        for i in 0..cnt {
            let entry_off = entries_start + i * 5;
            if self.data[entry_off] == target_key {
                let child_off = u32::from_le_bytes([
                    self.data[entry_off + 1],
                    self.data[entry_off + 2],
                    self.data[entry_off + 3],
                    self.data[entry_off + 4],
                ]) as usize;
                return (child_off < self.data.len()).then_some(child_off);
            }
        }
        None
    }
}

/// Prepared neural acoustic-to-score model backed by `audio2score.dnni` and `audio2score-b.bin`.
pub struct Audio2ScoreModel {
    tree: PreparedTree,
    pub trie: IntervalTrie,
    pub pool_factor: usize,
    pub frame_step_seconds: f64,
    pub stft_fft_size: usize,
    pub stft_hop_size: usize,
    pub stft_win_size: usize,
    pub stft_pad_left: usize,
    pub stft_pad_right: usize,
    stft_node: usize,
    language_phone_sets: Vec<usize>,
    multiphone_set: usize,
    acoustic_normalizer: usize,
    mel_projection: usize,
    wavenet_backbone: usize,
    bigru_1: usize,
    proj_1: usize,
    bigru_2: usize,
    proj_2: usize,
    phone_emb: usize,
    lang_emb: usize,
    phone_gru: usize,
    phone_ctx_proj: usize,
    phone_head: usize,
    onset_head: usize,
    slur_head: usize,
    voicing_head: usize,
    language_head: usize,
    note_std_norm: usize,
    net2_confidence: usize,
    net3_pitch_offset: usize,
}

pub struct AcousticOutputs {
    /// Flattened `(frames_5ms * 256)` 5ms residual WaveNet+BiGRU2 hidden states.
    pub hidden: Vec<f32>,
    /// Per-5ms-frame mean over channels `0..70` of the **normalized** mel features.
    pub mean_mel_5ms: Vec<f32>,
    /// Per-5ms-frame onset boundary probabilities `[0, 1]`.
    pub onset_prob: Vec<f32>,
    /// Per-5ms-frame legato/slur continuation probabilities `[0, 1]`.
    pub slur_prob: Vec<f32>,
    /// Per-5ms-frame vocal activity probabilities `[0, 1]`.
    pub voicing_prob: Vec<f32>,
    /// Per-5ms-frame softmax language probabilities `(frames_5ms * 5)`.
    pub lang_logits: Vec<f32>,
    pub frames_5ms: usize,
}

static CACHED_MODEL: OnceLock<Result<Audio2ScoreModel, String>> = OnceLock::new();

impl Audio2ScoreModel {
    /// Returns a shared, lazily loaded `Audio2ScoreModel` from disk.
    pub fn global() -> Result<&'static Self, String> {
        CACHED_MODEL
            .get_or_init(Self::load_default)
            .as_ref()
            .map_err(Clone::clone)
    }

    pub fn load_default() -> Result<Self, String> {
        let (dnni_path, bin_path) = locate_assets()?;
        let bytes = fs::read(&dnni_path)
            .map_err(|e| format!("Cannot read {}: {e}", dnni_path.display()))?;
        let tree = PreparedTree::prepare_embedded(&bytes)
            .map_err(|e| format!("Failed to parse audio2score.dnni: {e}"))?;
        let trie = IntervalTrie::load(&bin_path)?;
        Self::from_tree(tree, trie)
    }

    fn from_tree(tree: PreparedTree, trie: IntervalTrie) -> Result<Self, String> {
        let root_children = tree
            .node(tree.root_index())
            .map_err(voice_err)?
            .children
            .clone();
        if root_children.len() != ROOT_AUDIO2SCORE_CHILDREN {
            return Err(format!(
                "Unexpected number of audio2score.dnni root children: {}",
                root_children.len()
            ));
        }
        let pool_payload = tree.payload(tree.root_index()).map_err(voice_err)?;
        let pool_factor = if pool_payload.len() >= 4 {
            u32::from_le_bytes([pool_payload[0], pool_payload[1], pool_payload[2], pool_payload[3]])
                .max(1) as usize
        } else {
            2
        };

        let frontend_idx = root_children[0];
        let frontend_children = tree.node(frontend_idx).map_err(voice_err)?.children.clone();
        let frontend_payload = tree.payload(frontend_idx).map_err(voice_err)?;
        let frame_step_seconds = if frontend_payload.len() >= 4 {
            f32::from_le_bytes([
                frontend_payload[0],
                frontend_payload[1],
                frontend_payload[2],
                frontend_payload[3],
            ]) as f64
        } else {
            0.005
        };
        if frontend_children.len() < 6 {
            return Err("audio2score.dnni frontend configuration is missing a submodule".into());
        }
        let language_phone_sets = tree
            .node(frontend_children[0])
            .map_err(voice_err)?
            .children
            .clone();
        let stft_payload = tree.payload(frontend_children[4]).map_err(voice_err)?;
        let read_u32 = |off: usize, default: usize| -> usize {
            if stft_payload.len() >= off + 4 {
                u32::from_le_bytes([
                    stft_payload[off],
                    stft_payload[off + 1],
                    stft_payload[off + 2],
                    stft_payload[off + 3],
                ]) as usize
            } else {
                default
            }
        };
        let stft_fft_size = read_u32(4, 1024).max(64);
        let stft_hop_size = read_u32(8, 240).max(1);
        let stft_win_size = read_u32(12, stft_fft_size).clamp(1, stft_fft_size);
        let stft_pad_left = read_u32(16, stft_win_size / 2);
        let stft_pad_right = read_u32(20, stft_win_size / 2);

        let pitch_children = tree
            .node(root_children[15])
            .map_err(voice_err)?
            .children
            .clone();
        if pitch_children.len() < 3 {
            return Err("audio2score.dnni pitch correction module is missing a child node".into());
        }
        let norm_children = tree
            .node(pitch_children[0])
            .map_err(voice_err)?
            .children
            .clone();
        if norm_children.is_empty() {
            return Err("audio2score.dnni pitch normalization node is missing a submodule".into());
        }

        Ok(Self {
            tree,
            trie,
            pool_factor,
            frame_step_seconds,
            stft_fft_size,
            stft_hop_size,
            stft_win_size,
            stft_pad_left,
            stft_pad_right,
            stft_node: frontend_children[4],
            language_phone_sets,
            multiphone_set: frontend_children[1],
            acoustic_normalizer: frontend_children[3],
            mel_projection: frontend_children[5],
            wavenet_backbone: root_children[1],
            bigru_1: root_children[2],
            proj_1: root_children[3],
            bigru_2: root_children[4],
            proj_2: root_children[5],
            phone_emb: root_children[6],
            lang_emb: root_children[7],
            phone_gru: root_children[8],
            phone_ctx_proj: root_children[9],
            phone_head: root_children[10],
            onset_head: root_children[11],
            slur_head: root_children[12],
            voicing_head: root_children[13],
            language_head: root_children[14],
            note_std_norm: norm_children[0],
            net2_confidence: pitch_children[1],
            net3_pitch_offset: pitch_children[2],
        })
    }

    pub fn project_mel_frame(&self, mag_513: &[f32], out_72: &mut [f32]) -> Result<(), String> {
        self.tree
            .affine(self.mel_projection)
            .map_err(voice_err)?
            .execute_batch(mag_513, out_72, 1)
            .map_err(|e| format!("Mel projection failed: {e}"))
    }

    /// Returns periodic Hann window weights from the model asset or computed cosine formula.
    pub fn stft_window_weights(&self) -> Result<Vec<f32>, String> {
        let win_len = self.stft_win_size.max(1);
        let stft = self.tree.node(self.stft_node).map_err(voice_err)?;
        if let Some(&child_idx) = stft.children.first()
            && let Ok(weights) = self.tree.payload(child_idx)
                && weights.len() == win_len * 4 {
                    return Ok(weights
                        .as_chunks::<4>().0.iter()
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect());
                }
        let inv_n = (2.0 * std::f64::consts::PI) / win_len as f64;
        Ok((0..win_len)
            .map(|i| (0.5 - 0.5 * (inv_n * i as f64).cos()) as f32)
            .collect())
    }

    pub fn note_std_normalizer(&self) -> Result<&StandardNormalizer, String> {
        self.tree
            .standard_normalizer(self.note_std_norm)
            .map_err(voice_err)
    }

    pub fn acoustic_normalizer(&self) -> Result<&RangeNormalizer, String> {
        self.tree
            .range_normalizer(self.acoustic_normalizer)
            .map_err(voice_err)
    }

    pub fn multiphone_set(&self) -> Result<&PhoneSet, String> {
        match &self.tree.node(self.multiphone_set).map_err(voice_err)?.module {
            PreparedModule::PhoneSet(ps) => Ok(ps),
            _ => Err("Invalid multiphone node type".into()),
        }
    }

    pub fn language_phone_set(&self, lang_index: usize) -> Option<&PhoneSet> {
        let &node_idx = self.language_phone_sets.get(lang_index)?;
        match &self.tree.node(node_idx).ok()?.module {
            PreparedModule::PhoneSet(ps) => Some(ps),
            _ => None,
        }
    }

    /// Runs Module 1 (WaveNet + 2x pooled BiGRU stack + boundary/voicing/language heads).
    /// `raw_features_72` has shape `[frames, 72]`.
    pub fn forward_acoustic(&self, raw_features_72: &[f32]) -> Result<AcousticOutputs, String> {
        let norm = self.acoustic_normalizer()?;
        let mut normalized = vec![0.0_f32; raw_features_72.len()];
        norm.normalize(raw_features_72, &mut normalized, true)
            .map_err(|e| format!("Acoustic feature normalization failed: {e}"))?;
        let mean_mel_5ms: Vec<f32> = normalized
            .as_chunks::<72>().0.iter()
            .map(|row| row[..70].iter().sum::<f32>() / 70.0_f32)
            .collect();

        let mut rt = ModelRuntime::new(&self.tree);
        let seq_in = Sequence::from_values(72, normalized).map_err(voice_err)?;
        let wn_out = rt.execute(self.wavenet_backbone, &seq_in, true).map_err(voice_err)?;

        let pool = self.pool_factor.max(1);
        let channels = wn_out.channels;
        let frames_5ms = wn_out.frames;
        let pooled_frames = (frames_5ms / pool).max(1);
        let mut pooled_vals = vec![0.0_f32; pooled_frames * channels];
        let inv_pool = 1.0_f32 / pool as f32;
        for b in 0..pooled_frames {
            let start = b * pool;
            let end = (start + pool).min(frames_5ms);
            let dst = &mut pooled_vals[b * channels..(b + 1) * channels];
            let scale = if end - start == pool {
                inv_pool
            } else {
                1.0_f32 / (end - start).max(1) as f32
            };
            for src_f in start..end {
                let src = &wn_out.values[src_f * channels..(src_f + 1) * channels];
                for (d, &s) in dst.iter_mut().zip(src.iter()) {
                    *d += s * scale;
                }
            }
        }
        let pooled = Sequence::new(pooled_frames, channels, pooled_vals).map_err(voice_err)?;

        let gru1 = rt.execute(self.bigru_1, &pooled, true).map_err(voice_err)?;
        let h1_proj = rt.execute(self.proj_1, &gru1, true).map_err(voice_err)?;
        let mut h1_vals = pooled.values;
        for (h, &p) in h1_vals.iter_mut().zip(h1_proj.values.iter()) {
            *h += p;
        }
        let h1 = Sequence::new(pooled_frames, channels, h1_vals).map_err(voice_err)?;

        let gru2 = rt.execute(self.bigru_2, &h1, true).map_err(voice_err)?;
        let h2_proj = rt.execute(self.proj_2, &gru2, true).map_err(voice_err)?;

        // Upsample pooled BiGRU projections back onto the 5 ms WaveNet output sequence before the 4 heads.
        let mut hidden_vals = wn_out.values;
        for f in 0..frames_5ms {
            let b = (f / pool).min(pooled_frames - 1);
            let dst = &mut hidden_vals[f * channels..(f + 1) * channels];
            let p1 = &h1_proj.values[b * channels..(b + 1) * channels];
            let p2 = &h2_proj.values[b * channels..(b + 1) * channels];
            for i in 0..channels {
                dst[i] += p1[i] + p2[i];
            }
        }
        let h_seq = Sequence::new(frames_5ms, channels, hidden_vals).map_err(voice_err)?;

        let onset_raw = rt.execute(self.onset_head, &h_seq, true).map_err(voice_err)?;
        let slur_raw = rt.execute(self.slur_head, &h_seq, true).map_err(voice_err)?;
        let voicing_raw = rt.execute(self.voicing_head, &h_seq, true).map_err(voice_err)?;
        let mut lang_out = rt.execute(self.language_head, &h_seq, true).map_err(voice_err)?;

        let mut onset_prob = vec![0.0_f32; onset_raw.values.len()];
        let mut slur_prob = vec![0.0_f32; slur_raw.values.len()];
        let mut voicing_prob = vec![0.0_f32; voicing_raw.values.len()];
        UnaryOperator::Sigmoid
            .execute(&onset_raw.values, &mut onset_prob)
            .map_err(|e| format!("Sigmoid failed: {e}"))?;
        UnaryOperator::Sigmoid
            .execute(&slur_raw.values, &mut slur_prob)
            .map_err(|e| format!("Sigmoid failed: {e}"))?;
        UnaryOperator::Sigmoid
            .execute(&voicing_raw.values, &mut voicing_prob)
            .map_err(|e| format!("Sigmoid failed: {e}"))?;

        for frame_langs in lang_out.values.as_chunks_mut::<5>().0 {
            softmax::execute(frame_langs).map_err(|e| format!("Language softmax failed: {e}"))?;
        }

        Ok(AcousticOutputs {
            hidden: h_seq.values,
            mean_mel_5ms,
            onset_prob,
            slur_prob,
            voicing_prob,
            lang_logits: lang_out.values,
            frames_5ms,
        })
    }

    /// Runs Module 2 (`Net2`: confidence weight) and Module 3 (`Net3`: F0 refinement offset)
    /// over a frame-aligned sequence (`frames x 10` and `frames x 2`).
    pub fn forward_pitch_refinement(
        &self,
        feat10: &[f32],
        feat2: &[f32],
    ) -> Result<(Vec<f32>, Vec<f32>), String> {
        let mut rt = ModelRuntime::new(&self.tree);
        let seq10 = Sequence::from_values(10, feat10.to_vec()).map_err(voice_err)?;
        let mut w_out = rt
            .execute(self.net2_confidence, &seq10, true)
            .map_err(voice_err)?;
        for w in &mut w_out.values {
            let sig = 1.0_f32 / (1.0_f32 + (-*w).exp());
            *w = sig + 0.01;
        }

        let seq2 = Sequence::from_values(2, feat2.to_vec()).map_err(voice_err)?;
        let d_out = rt
            .execute(self.net3_pitch_offset, &seq2, true)
            .map_err(voice_err)?;
        Ok((w_out.values, d_out.values))
    }

    /// Runs the autoregressive Phone GRU decoder (`[219]/[221]/[237]/[234]/[245]`) for
    /// segmented intervals `(start_10ms, end_10ms, is_voiced)`, returning native phone strings per note.
    /// Runs beam search (`beam = 20`) over collapsed intervals `(start_10ms, end_10ms, is_voiced)`.
    pub fn decode_phonemes(
        &self,
        hidden_256: &[f32],
        total_5ms_frames: usize,
        segments: &[(usize, usize, bool)],
        lang_index: usize,
    ) -> Result<Vec<Vec<String>>, String> {
        if segments.is_empty() || total_5ms_frames == 0 {
            return Ok(Vec::new());
        }
        let multiphone = self.multiphone_set()?;
        let lang_set = self.language_phone_set(
            lang_index.min(self.language_phone_sets.len().saturating_sub(1)),
        );
        let phone_emb = self.embedding(self.phone_emb)?;
        let lang_emb = self.embedding(self.lang_emb)?;
        let ctx_proj = self.tree.affine(self.phone_ctx_proj).map_err(voice_err)?;
        let gru = self.gru(self.phone_gru)?;

        let l_dim = lang_emb.features();
        let mut lang_vec = vec![0.0_f32; l_dim];
        lang_emb
            .execute(&[lang_index as f32], &mut lang_vec)
            .map_err(|e| format!("Language embedding failed: {e}"))?;

        let masks = build_phone_masks(multiphone, lang_set);
        let to_local = build_local_symbol_map(lang_set);
        let ctx = PhonemeDecodeCtx {
            hidden_256,
            total_5ms_frames,
            segments,
            phone_emb,
            ctx_proj,
            gru,
            lang_vec: &lang_vec,
            masks: &masks,
        };
        let mut scratch = PhonemeStepScratch::new(phone_emb.features(), l_dim);

        const BEAM_WIDTH: usize = 20;
        const PRUNE_MARGIN: f32 = 4.0;
        let mut beams = vec![PhonemeBeam::initial(gru.new_state())];
        let mut rt = ModelRuntime::new(&self.tree);

        loop {
            let mut next_beams = Vec::new();
            let mut still_active = false;

            for beam in &beams {
                if beam.done {
                    next_beams.push(beam.clone());
                    continue;
                }
                let candidates = collect_beam_candidates(beam, PRUNE_MARGIN);
                for chosen_id in candidates {
                    let mut branched = beam.clone();
                    let active = step_phoneme_beam(
                        self.phone_head,
                        &mut rt,
                        &ctx,
                        &mut scratch,
                        &mut branched,
                        chosen_id,
                    )?;
                    if active {
                        still_active = true;
                    }
                    next_beams.push(branched);
                }
            }

            next_beams.sort_by(|a, b| b.max_total.total_cmp(&a.max_total));
            next_beams.truncate(BEAM_WIDTH);
            beams = next_beams;
            if !still_active {
                break;
            }
        }

        let mut results = vec![Vec::new(); segments.len()];
        if let Some(best) = beams.first() {
            for &(iv, id) in &best.history {
                if id == PHONEME_BLANK_ID || iv >= segments.len() {
                    continue;
                }
                if let Some(sym) = multiphone.symbols.get(id) {
                    let native = to_local.get(sym.as_str()).copied().unwrap_or(sym.as_str());
                    results[iv].push(native.to_string());
                }
            }
        }
        Ok(results)
    }

    fn embedding(&self, idx: usize) -> Result<&Embedding, String> {
        match &self.tree.node(idx).map_err(voice_err)?.module {
            PreparedModule::Embedding(emb) => Ok(emb),
            _ => Err("Expected an Embedding node".into()),
        }
    }

    fn gru(&self, idx: usize) -> Result<&Gru, String> {
        match &self.tree.node(idx).map_err(voice_err)?.module {
            PreparedModule::Gru(gru) => Ok(gru),
            _ => Err("Expected a GRU node".into()),
        }
    }
}

const PHONEME_BLANK_ID: usize = 0x6b;

struct PhoneMasks {
    lang_mask: Vec<f32>,
    vowel_or_silence: Vec<bool>,
    rest_only: Vec<bool>,
}

#[derive(Clone)]
struct PhonemeBeam {
    history: Vec<(usize, usize)>,
    gru_state: GruState,
    next_log_probs: Vec<f32>,
    score: f32,
    max_lp: f32,
    max_total: f32,
    done: bool,
}

impl PhonemeBeam {
    fn initial(gru_state: GruState) -> Self {
        Self {
            history: Vec::new(),
            gru_state,
            next_log_probs: Vec::new(),
            score: 0.0,
            max_lp: 0.0,
            max_total: 0.0,
            done: false,
        }
    }
}

struct PhonemeDecodeCtx<'a> {
    hidden_256: &'a [f32],
    total_5ms_frames: usize,
    segments: &'a [(usize, usize, bool)],
    phone_emb: &'a Embedding,
    ctx_proj: &'a Affine,
    gru: &'a Gru,
    lang_vec: &'a [f32],
    masks: &'a PhoneMasks,
}

struct PhonemeStepScratch {
    phone_vec: Vec<f32>,
    concat_in: Vec<f32>,
    emb_512: Vec<f32>,
    probs: Vec<f32>,
    p_dim: usize,
}

impl PhonemeStepScratch {
    fn new(p_dim: usize, l_dim: usize) -> Self {
        Self {
            phone_vec: vec![0.0_f32; p_dim],
            concat_in: vec![0.0_f32; p_dim + l_dim],
            emb_512: vec![0.0_f32; 512],
            probs: vec![0.0_f32; PHONEME_BLANK_ID + 1],
            p_dim,
        }
    }
}

fn build_phone_masks(multiphone: &PhoneSet, lang_set: Option<&PhoneSet>) -> PhoneMasks {
    let vocab_len = PHONEME_BLANK_ID + 1;
    let mut lang_mask = vec![0.0_f32; vocab_len];
    lang_mask[PHONEME_BLANK_ID] = 1.0;
    if let Some(ls) = lang_set {
        for mapped in &ls.mapped_symbols {
            let found = multiphone
                .lookup(mapped)
                .or_else(|| (mapped == "sil").then(|| multiphone.lookup("silence")).flatten());
            if let Some(info) = found
                && info.stored_index < PHONEME_BLANK_ID {
                    lang_mask[info.stored_index] = 1.0;
                }
        }
    } else {
        lang_mask.fill(1.0);
    }
    let vowel_or_silence = (0..PHONEME_BLANK_ID)
        .map(|id| {
            multiphone
                .classes_by_symbol
                .get(id)
                .is_some_and(|c| c == "silence" || c == "vowel" || c == "diphthong")
        })
        .collect();
    let rest_only = (0..PHONEME_BLANK_ID)
        .map(|id| {
            multiphone
                .classes_by_symbol
                .get(id)
                .is_some_and(|c| c == "silence" || c == "breath")
        })
        .collect();
    PhoneMasks {
        lang_mask,
        vowel_or_silence,
        rest_only,
    }
}

fn build_local_symbol_map(lang_set: Option<&PhoneSet>) -> std::collections::HashMap<&str, &str> {
    let mut to_local = std::collections::HashMap::new();
    if let Some(ls) = lang_set {
        for (i, mapped) in ls.mapped_symbols.iter().enumerate() {
            if let Some(local) = ls.symbols.get(i) {
                to_local.entry(mapped.as_str()).or_insert(local.as_str());
            }
        }
    }
    to_local
}

fn collect_beam_candidates(beam: &PhonemeBeam, margin: f32) -> Vec<usize> {
    if beam.next_log_probs.is_empty() {
        return vec![PHONEME_BLANK_ID];
    }
    let cutoff = beam.max_lp - margin;
    let mut out: Vec<usize> = beam
        .next_log_probs
        .iter()
        .enumerate()
        .filter_map(|(id, &lp)| (lp > -1e9_f32 && lp > cutoff).then_some(id))
        .collect();
    if out.is_empty() {
        out.push(PHONEME_BLANK_ID);
    }
    out
}

fn step_phoneme_beam(
    phone_head: usize,
    rt: &mut ModelRuntime<'_>,
    ctx: &PhonemeDecodeCtx<'_>,
    scratch: &mut PhonemeStepScratch,
    beam: &mut PhonemeBeam,
    chosen_id: usize,
) -> Result<bool, String> {
    if !beam.next_log_probs.is_empty() {
        beam.score += beam.next_log_probs[chosen_id];
    }
    let interval_idx = if chosen_id == PHONEME_BLANK_ID {
        beam.history.last().map_or(0, |&(iv, _)| iv + 1)
    } else {
        beam.history.last().map_or(0, |&(iv, _)| iv)
    };
    if interval_idx >= ctx.segments.len() {
        beam.max_total = beam.score;
        beam.done = true;
        return Ok(false);
    }
    beam.history.push((interval_idx, chosen_id));

    let has_vowel = beam
        .history
        .iter()
        .rev()
        .take_while(|&&(_, id)| id != PHONEME_BLANK_ID)
        .any(|&(_, id)| id < PHONEME_BLANK_ID && ctx.masks.vowel_or_silence[id]);

    let (start, end, is_voiced) = ctx.segments[interval_idx];
    let s_idx = start.min(ctx.total_5ms_frames - 1);
    let e_idx = end.min(ctx.total_5ms_frames - 1);
    let h_start = &ctx.hidden_256[s_idx * 256..(s_idx + 1) * 256];
    let h_end = &ctx.hidden_256[e_idx * 256..(e_idx + 1) * 256];

    ctx.phone_emb
        .execute(&[chosen_id as f32], &mut scratch.phone_vec)
        .map_err(|e| format!("Phoneme embedding failed: {e}"))?;
    scratch.concat_in[..scratch.p_dim].copy_from_slice(&scratch.phone_vec);
    scratch.concat_in[scratch.p_dim..].copy_from_slice(ctx.lang_vec);
    ctx.ctx_proj
        .execute_batch(&scratch.concat_in, &mut scratch.emb_512, 1)
        .map_err(|e| format!("Phoneme projection failed: {e}"))?;
    for i in 0..256 {
        scratch.emb_512[i] += h_start[i];
        scratch.emb_512[256 + i] += h_end[i];
    }
    ctx.gru
        .step(&scratch.emb_512, &mut beam.gru_state)
        .map_err(|e| format!("Phoneme GRU step failed: {e}"))?;

    let head_in = Sequence::new(1, 512, beam.gru_state.hidden().to_vec()).map_err(voice_err)?;
    let head_out = rt.execute(phone_head, &head_in, false).map_err(voice_err)?;
    let n_probs = scratch.probs.len();
    scratch.probs.copy_from_slice(&head_out.values[..n_probs]);
    softmax::execute(&mut scratch.probs).map_err(|e| format!("Softmax failed: {e}"))?;

    let first_in_rest = !is_voiced && chosen_id == PHONEME_BLANK_ID;
    let mut sum_p = 0.0_f32;
    for id in 0..n_probs {
        let mut p = scratch.probs[id] * ctx.masks.lang_mask[id];
        if has_vowel && id < PHONEME_BLANK_ID && ctx.masks.vowel_or_silence[id] {
            p = 0.0;
        }
        if first_in_rest && (id >= PHONEME_BLANK_ID || !ctx.masks.rest_only[id]) {
            p = 0.0;
        }
        scratch.probs[id] = p;
        sum_p += p;
    }

    if beam.next_log_probs.len() != n_probs {
        beam.next_log_probs.resize(n_probs, 0.0);
    }
    let inv_sum = if sum_p > 0.0 { 1.0 / sum_p } else { 0.0 };
    let mut max_lp = -1e10_f32;
    for (&p, dst) in scratch.probs.iter().zip(beam.next_log_probs.iter_mut()) {
        if sum_p > 0.0 && p > 0.0 {
            let norm_p = (p * inv_sum) as f64;
            let lp = (norm_p + 1e-50).ln() as f32;
            *dst = lp;
            if lp > max_lp {
                max_lp = lp;
            }
        } else {
            *dst = -1e10_f32;
        }
    }
    beam.max_lp = max_lp;
    beam.max_total = beam.score + max_lp;
    Ok(true)
}

fn locate_assets() -> Result<(PathBuf, PathBuf), String> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
            if let Some(grand) = parent.parent() {
                dirs.push(grand.to_path_buf());
            }
        }
    dirs.push(PathBuf::from(r"C:\Program Files\Synthesizer V Studio 2 Pro"));
    dirs.push(PathBuf::from(r"C:\Program Files\Synthesizer V Studio Pro"));

    for dir in dirs {
        let dnni = dir.join("audio2score.dnni");
        let bin = dir.join("audio2score-b.bin");
        if dnni.is_file() && bin.is_file() {
            return Ok((dnni, bin));
        }
    }
    Err("R3 audio2score.dnni / audio2score-b.bin model files were not found".into())
}

fn voice_err(e: VoiceError) -> String {
    e.to_string()
}

#[allow(dead_code)]
fn affine_ref(_a: &Affine, _m: MatrixError) {}
