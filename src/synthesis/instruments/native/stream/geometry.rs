use super::super::{Result, program::Node};
use std::ops::Range;

pub(super) fn shape(node: &Node, args: &[Vec<usize>], module: Option<&Node>) -> Result<Vec<usize>> {
    let first = args
        .first()
        .ok_or("Instrument stream operation has no input")?;
    let mut result = first.clone();
    match node.opcode {
        2 => {
            result = node
                .shape
                .iter()
                .enumerate()
                .map(|(axis, size)| {
                    if *size == 0 && axis < 2 {
                        first[axis]
                    } else {
                        *size
                    }
                })
                .collect();
        }
        3 => {
            let axis = node.p(0);
            for arg in args.iter().skip(1) {
                for i in 0..result.len() {
                    result[i] = if i == axis {
                        result[i] + arg[i]
                    } else {
                        result[i].max(arg[i])
                    };
                }
            }
        }
        0x100 => {
            result[1] *= node.p(2) + 1;
            result[2] = *node.shape.last().unwrap();
        }
        0x200 => {
            result[1] = args
                .get(1)
                .map_or(first[1] + node.p(2) + node.p(5), |v| v[1]);
            result[1] = result[1].div_ceil(node.p(7)) * node.p(7);
        }
        0x800 | 0x801 => {
            let module = module.ok_or("Instrument stream convolution module")?;
            let reach = (module.shape[0] - 1) * module.p(1);
            result[1] = if node.opcode == 0x801 {
                (first[1] - 1) * module.p(0) + reach + 1 - node.p(0) - node.p(1)
            } else {
                first[1].saturating_sub(reach + 1) / module.p(0) + usize::from(first[1] > reach)
            };
            result[2] = module.shape[1];
        }
        0x804..=0x807 => result[2] = node.shape[2],
        0x900 => *result.last_mut().unwrap() = first.last().unwrap() / 2 + 1,
        0x902 => {
            let size = 2 * (node.shape[2] - 1);
            result[1] = first[1].saturating_sub(size) / node.p(0) + usize::from(first[1] >= size);
            result[2] = node.shape[2];
        }
        0x903 => {
            result[1] = (first[1] - 1) * node.p(0);
            result[2] = 1;
        }
        0xb00 => {
            result[1] *= node.p(1);
            result[2] = 1;
        }
        0xb02 => {
            result[1] = (first[1] - 1) * node.p(1);
            result[2] = 1;
        }
        0x701 => result[node.p(0)] = 1,
        _ => {
            for arg in args.iter().skip(1) {
                for (size, other) in result.iter_mut().zip(arg) {
                    *size = (*size).max(*other);
                }
            }
        }
    }
    if result.contains(&0) {
        return Err("Empty instrument stream geometry".into());
    }
    Ok(result)
}

/// Input interval needed to produce an output interval, before clipping to the input.
pub(super) fn bounds(
    node: &Node,
    module: Option<&Node>,
    output: Range<usize>,
    input_frames: usize,
    conditional_reach: (usize, usize),
) -> Range<usize> {
    let (start, end) = (output.start, output.end);
    let range = match node.opcode {
        0x100 => start / (node.p(2) + 1)..end.div_ceil(node.p(2) + 1),
        0x200 => start.saturating_sub(node.p(2))..end.saturating_sub(node.p(2)),
        0x800 => {
            let module = module.unwrap();
            start * module.p(0)..(end - 1) * module.p(0) + (module.shape[0] - 1) * module.p(1) + 1
        }
        0x801 => {
            let module = module.unwrap();
            let reach = (module.shape[0] - 1) * module.p(1);
            (start + node.p(0))
                .saturating_sub(reach)
                .div_ceil(module.p(0))..(end - 1 + node.p(0)) / module.p(0) + 1
        }
        0x804..=0x806 => {
            start.saturating_sub(conditional_reach.0)..end.saturating_add(conditional_reach.1)
        }
        0x902 => start * node.p(0)..(end - 1) * node.p(0) + 2 * (node.shape[2] - 1),
        0x903 => {
            // The caller supplies the FFT width through conditional_reach.0.
            let size = conditional_reach.0;
            (start + size / 2)
                .saturating_sub(size - 1)
                .div_ceil(node.p(0))..(end - 1 + size / 2) / node.p(0) + 1
        }
        0xb00 | 0xb02 => start / node.p(1)..end.div_ceil(node.p(1)) + 1,
        _ => output,
    };
    let start = range.start.min(input_frames.saturating_sub(1));
    let end = range.end.min(input_frames).max(start + 1);
    start..end
}
