pub(super) mod buffer;
mod geometry;
mod harmonics;
mod operations;

use super::{
    Result, conditional,
    program::{Node, Program, stream_profiles},
    tensor::Tensor,
};
use buffer::{Buffer, Pool};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) type Input<'a> = dyn FnMut(u32, Range<usize>) -> Result<Tensor> + 'a;

struct NodePlan {
    alias: usize,
    inputs: Vec<usize>,
    module: Option<usize>,
    consumers: Vec<(usize, Option<usize>)>,
    constant: bool,
    quantum: usize,
    capacity_frames: usize,
    reach: (usize, usize),
}

pub(super) struct Graph {
    program: Program,
    nodes: Arc<[Node]>,
    plan: Vec<NodePlan>,
    shapes: Vec<Vec<usize>>,
    reachable: Vec<bool>,
    buffers: Vec<Buffer>,
    constants: Vec<Option<Tensor>>,
    recurrence: Vec<Vec<f64>>,
    gru: Vec<Vec<f32>>,
    harmonics: Vec<Option<harmonics::Harmonics>>,
    conditional: Vec<Option<conditional::stream::State>>,
    outputs: HashMap<u32, usize>,
    output_consumed: Vec<(usize, usize)>,
    output_floor: Vec<usize>,
    work_stack: Vec<(usize, Range<usize>)>,
    pool: Pool,
    cancel: Arc<AtomicBool>,
}

impl Graph {
    pub fn new(
        mut program: Program,
        inputs: &HashMap<u32, Vec<usize>>,
        tags: &[u32],
        block_frames: usize,
        prefer_floor: bool,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        let nodes = program.nodes.clone();
        let count = nodes.len();
        let mut raw_outputs = Vec::with_capacity(tags.len());
        for &tag in tags {
            let index = nodes
                .iter()
                .position(|n| n.tag == tag)
                .ok_or("Instrument stream output absent")?;
            raw_outputs.push((tag, index));
        }
        let mut reachable = vec![false; count];
        let mut pending: Vec<_> = raw_outputs.iter().map(|&(_, i)| i).collect();
        while let Some(index) = pending.pop() {
            if reachable[index] {
                continue;
            }
            reachable[index] = true;
            for port in ports(&nodes[index]) {
                if port >= index {
                    return Err("Instrument stream dependency order".into());
                }
                pending.push(port);
            }
        }
        // Native 94f10 uses ceiling selection; pitch pass 73380 uses floor.
        let profile = stream_profiles::select(&program.stream_profiles, block_frames, prefer_floor)
            .ok_or("Instrument streaming profiles absent")?;
        let stream_metadata = profile.nodes.clone();
        let mut shapes = vec![Vec::new(); count];
        let mut plan: Vec<NodePlan> = (0..count)
            .map(|i| NodePlan {
                alias: i,
                inputs: Vec::new(),
                module: None,
                consumers: Vec::new(),
                constant: false,
                quantum: 1,
                capacity_frames: 0,
                reach: (0, 0),
            })
            .collect();
        for index in 0..count {
            let node = &nodes[index];
            if !reachable[index] || node.kind == 2 {
                continue;
            }
            let metadata = stream_metadata[index];
            plan[index].constant = metadata[0] == 0;
            plan[index].quantum = (metadata[0] as usize).max(1);
            plan[index].capacity_frames = metadata[3] as usize;
            let module = ports(node).find(|p| nodes[*p].kind == 2);
            plan[index].module = module;
            shapes[index] = if let Some(shape) = inputs.get(&node.tag) {
                shape.clone()
            } else if node.kind == 1 && node.opcode == 0 {
                node.shape.clone()
            } else {
                if (0x804..=0x806).contains(&node.opcode) {
                    let module_idx = module.ok_or("Instrument stream conditional module")?;
                    plan[index].reach = program
                        .conditional(module_idx, &nodes[module_idx], node.opcode)?
                        .reach();
                }
                let args: Vec<_> = ports(node)
                    .filter(|p| nodes[*p].kind != 2)
                    .map(|p| shapes[p].clone())
                    .collect();
                geometry::shape(node, &args, module.map(|p| &nodes[p]))?
            };
            if node.opcode == 0x903 {
                let first = ports(node).find(|p| nodes[*p].kind != 2).unwrap();
                plan[index].reach.0 = 2 * (shapes[first][2] - 1);
            }
            let node_inputs: Vec<usize> = ports(node)
                .filter(|p| nodes[*p].kind != 2)
                .map(|p| plan[p].alias)
                .collect();
            if node.opcode == 2
                && node_inputs.len() == 1
                && module.is_none()
                && !inputs.contains_key(&node.tag)
            {
                let src = node_inputs[0];
                if shapes[index] == shapes[src]
                    && node.offset == 0
                    && plan[index].constant == plan[src].constant
                    && node.dtype == nodes[src].dtype
                    && is_contiguous_strides(&shapes[src], &node.strides)
                {
                    plan[index].alias = src;
                    continue;
                }
            }
            plan[index].inputs = node_inputs;
        }
        for index in 0..count {
            if !reachable[index] || nodes[index].kind == 2 || plan[index].alias != index {
                continue;
            }
            let module = plan[index].module;
            for p_idx in 0..plan[index].inputs.len() {
                let p = plan[index].inputs[p_idx];
                if !plan[p].consumers.iter().any(|&(c, _)| c == index) {
                    plan[p].consumers.push((index, module));
                }
            }
        }
        let mut outputs = HashMap::with_capacity(raw_outputs.len());
        let mut output_floor = vec![usize::MAX; count];
        for (tag, index) in raw_outputs {
            let aliased = plan[index].alias;
            outputs.insert(tag, aliased);
            output_floor[aliased] = 0;
        }
        let buffers = stream_metadata.iter().map(|metadata| Buffer::with_profile(metadata[3] as usize)).collect();
        Ok(Self {
            program,
            nodes,
            plan,
            shapes,
            reachable,
            buffers,
            constants: vec![None; count],
            recurrence: vec![Vec::new(); count],
            gru: vec![Vec::new(); count],
            harmonics: (0..count).map(|_| None).collect(),
            conditional: (0..count).map(|_| None).collect(),
            outputs,
            output_consumed: Vec::with_capacity(tags.len()),
            output_floor,
            work_stack: Vec::with_capacity(64),
            pool: Pool::default(),
            cancel,
        })
    }

    pub fn shape(&self, tag: u32) -> Result<&[usize]> {
        self.outputs
            .get(&tag)
            .map(|i| self.shapes[*i].as_slice())
            .ok_or("Instrument stream output shape absent".into())
    }

    pub fn set_cancel(&mut self, cancel: Arc<AtomicBool>) {
        self.program.set_cancel(cancel.clone());
        self.cancel = cancel;
    }

    pub fn read(&mut self, tag: u32, range: Range<usize>, input: &mut Input<'_>) -> Result<Tensor> {
        let index = *self
            .outputs
            .get(&tag)
            .ok_or("Instrument stream output absent")?;
        if let Some((_, through)) = self.output_consumed.iter_mut().find(|(i, _)| *i == index) {
            *through = (*through).max(range.end);
        } else {
            self.output_consumed.push((index, range.end));
        }
        self.ensure(index, range.clone(), input)?;
        if self.plan[index].constant {
            Ok(self.constants[index].as_ref().unwrap().clone())
        } else {
            self.buffers[index].read(range)
        }
    }

    fn ensure(
        &mut self,
        root_index: usize,
        root_range: Range<usize>,
        input: &mut Input<'_>,
    ) -> Result<()> {
        let root = self.plan[root_index].alias;
        if self.plan[root].constant {
            if self.constants[root].is_some() {
                return Ok(());
            }
        } else {
            if root_range.is_empty() || root_range.end > self.shapes[root][1] {
                return Err(format!(
                    "Invalid instrument stream interval for node {root}: {root_range:?}, shape {:?}",
                    self.shapes[root]
                ));
            }
            if root_range.end <= self.buffers[root].end {
                return Ok(());
            }
        }
        self.work_stack.clear();
        self.work_stack.push((root, root_range));
        while let Some(&(cur_raw, ref needed_ref)) = self.work_stack.last() {
            let cur = self.plan[cur_raw].alias;
            let cur_range = needed_ref.clone();
            if self.plan[cur].constant {
                if self.constants[cur].is_some() {
                    self.work_stack.pop();
                    continue;
                }
                let mut missing = false;
                for &p in &self.plan[cur].inputs {
                    if self.constants[p].is_none() {
                        self.work_stack.push((p, 0..1));
                        missing = true;
                    }
                }
                if missing {
                    continue;
                }
                let node = &self.nodes[cur];
                let value = if node.kind == 1 && node.opcode == 0 {
                    self.program
                        .tensor(
                            *node
                                .resources
                                .get(&0)
                                .ok_or("Instrument stream constant resource")?,
                            node.dtype,
                        )?
                        .view(node.shape.clone(), node.strides.clone(), node.offset)?
                } else {
                    let args: Vec<_> = self.plan[cur]
                        .inputs
                        .iter()
                        .map(|&p| self.constants[p].as_ref().unwrap().clone())
                        .collect();
                    let module = self.plan[cur].module.map(|m| (m, self.nodes[m].clone()));
                    self.program.operation(node, &args, module)?
                };
                self.constants[cur] = Some(value);
                self.work_stack.pop();
                continue;
            }
            if cur_range.is_empty() || cur_range.end > self.shapes[cur][1] {
                return Err(format!(
                    "Invalid instrument stream interval for node {cur}: {cur_range:?}, shape {:?}",
                    self.shapes[cur]
                ));
            }
            let start = self.buffers[cur].end;
            if cur_range.end <= start {
                self.work_stack.pop();
                continue;
            }
            if self.cancel.load(Ordering::Relaxed) {
                return Err("Instrument render cancelled".into());
            }
            let end = (cur_range.end.div_ceil(self.plan[cur].quantum) * self.plan[cur].quantum)
                .min(self.shapes[cur][1]);
            let range = start..end;
            let is_input = self.nodes[cur].opcode == 0 && matches!(self.nodes[cur].kind, 0 | 3);
            if !is_input {
                let mut missing = false;
                for arg_idx in 0..self.plan[cur].inputs.len() {
                    let parent = self.plan[cur].inputs[arg_idx];
                    let Some(needed) = self.required_parent_range(cur, arg_idx, parent, range.clone())?
                    else {
                        continue;
                    };
                    let ready = if self.plan[parent].constant {
                        self.constants[parent].is_some()
                    } else {
                        needed.end <= self.buffers[parent].end
                    };
                    if !ready {
                        self.work_stack.push((parent, needed));
                        missing = true;
                    }
                }
                if missing {
                    continue;
                }
            }
            self.work_stack.pop();
            let value = if is_input {
                input(self.nodes[cur].tag, range.clone())?
            } else {
                self.compute(cur, range.clone())?
            };
            if value.shape[1] != range.len() || value.shape[0] != 1 {
                return Err(format!(
                    "Instrument stream node {cur} returned {:?} for {start}..{end}",
                    value.shape
                ));
            }
            if self.nodes[cur].dtype != 242 && !value.finite() {
                return Err(format!("Nonfinite instrument stream node {cur}"));
            }
            self.buffers[cur].append_pooled(value, &mut self.pool)?;
            for i in 0..self.plan[cur].inputs.len() {
                let parent = self.plan[cur].inputs[i];
                self.release_node(parent);
            }
        }
        Ok(())
    }

    fn required_parent_range(
        &mut self,
        cur: usize,
        arg_idx: usize,
        parent: usize,
        range: Range<usize>,
    ) -> Result<Option<Range<usize>>> {
        if self.plan[parent].constant {
            return Ok(Some(0..1));
        }
        let opcode = self.nodes[cur].opcode;
        if opcode == 0x200 && arg_idx >= 1 {
            return Ok(None);
        }
        if (0x804..=0x806).contains(&opcode) {
            let module_idx = self.plan[cur]
                .module
                .ok_or("Instrument streaming conditional module")?;
            let network = self
                .program
                .conditional(module_idx, &self.nodes[module_idx], opcode)?;
            let total = self.shapes[cur][1];
            let (x_end, cond_end) =
                network.max_input_ends(range.end, total, self.plan[cur].quantum);
            return Ok(Some(if arg_idx == 0 {
                range.start.saturating_sub(self.plan[cur].reach.0)
                    ..x_end.min(self.shapes[parent][1])
            } else {
                range.start..cond_end.min(self.shapes[parent][1])
            }));
        }
        if opcode == 0xb00 && self.plan[cur].inputs.len() == 1 {
            let total = self.shapes[parent][1];
            let hop = self.nodes[cur].p(1);
            let first = if range.start == 0 {
                0
            } else {
                range.start / hop + 1
            };
            let last = range.end / hop;
            return Ok(Some(first.min(total - 1)..(last + 1).min(total)));
        }
        let module = self.plan[cur].module.map(|m| &self.nodes[m]);
        Ok(Some(geometry::bounds(
            &self.nodes[cur],
            module,
            range,
            self.shapes[parent][1],
            self.plan[cur].reach,
        )))
    }

    /// Reads return owned tensors, so completed output intervals do not pin the
    /// previous packet in every graph's ring. Internal consumers retain their
    /// own history through release_node's dependency bounds.
    pub fn release_consumed(&mut self) {
        for i in 0..self.output_consumed.len() {
            let (index, through) = self.output_consumed[i];
            self.output_floor[index] = through;
        }
        for index in 0..self.buffers.len() {
            if self.reachable[index] && self.plan[index].alias == index {
                self.release_node(index);
            }
        }
        self.output_consumed.clear();
    }

    fn release_node(&mut self, index: usize) {
        if self.nodes[index].kind == 2
            || self.plan[index].constant
            || self.plan[index].alias != index
        {
            return;
        }
        let mut keep = self.buffers[index].end.min(self.output_floor[index]);
        for &(consumer, module) in &self.plan[index].consumers {
            let next = self.buffers[consumer].end;
            if next == self.shapes[consumer][1] {
                continue;
            }
            let node = &self.nodes[consumer];
            let module = module.map(|p| &self.nodes[p]);
            keep = keep.min(
                geometry::bounds(
                    node,
                    module,
                    next..next + 1,
                    self.shapes[index][1],
                    self.plan[consumer].reach,
                )
                .start,
            );
        }
        self.buffers[index].discard_before_pooled(keep, &mut self.pool);
    }
}

fn is_contiguous_strides(shape: &[usize], strides: &[isize]) -> bool {
    if shape.len() != strides.len() {
        return false;
    }
    let mut expected = 1isize;
    for (i, (&dim, &stride)) in shape.iter().zip(strides).enumerate().rev() {
        if i == 0 && dim == 1 {
            continue;
        }
        if dim > 1 && stride != expected {
            return false;
        }
        expected *= dim as isize;
    }
    true
}

fn ports(node: &Node) -> impl Iterator<Item = usize> + '_ {
    node.ports
        .iter()
        .copied()
        .filter(|p| *p != 65535)
        .map(usize::from)
}
