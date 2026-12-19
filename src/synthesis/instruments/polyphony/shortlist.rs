use super::search::State;

// Matches MSVC partial_sort heap tie ordering so symmetric voice assignments
// remain deterministic across candidates.
fn adjust(states: &mut [State], mut hole: usize, count: usize, value: State) {
    let top = hole;
    let mut child = hole * 2 + 2;
    while child < count {
        if states[child].cost < states[child - 1].cost {
            child -= 1;
        }
        states[hole] = states[child].clone();
        hole = child;
        child = hole * 2 + 2;
    }
    if child == count {
        states[hole] = states[child - 1].clone();
        hole = child - 1;
    }
    while hole > top {
        let parent = (hole - 1) / 2;
        if states[parent].cost >= value.cost {
            break;
        }
        states[hole] = states[parent].clone();
        hole = parent;
    }
    states[hole] = value;
}

pub(super) fn retain(states: &mut Vec<State>, count: usize) {
    for hole in (0..count / 2).rev() {
        let value = states[hole].clone();
        adjust(states, hole, count, value);
    }
    for index in count..states.len() {
        if states[index].cost < states[0].cost {
            let value = states[index].clone();
            states[index] = states[0].clone();
            adjust(states, 0, count, value);
        }
    }
    for end in (1..count).rev() {
        let value = states[end].clone();
        states[end] = states[0].clone();
        adjust(states, 0, end, value);
    }
    states.truncate(count);
}
