use super::*;

const KEY: RouteKey = RouteKey {
    owner: 1,
    target: 0,
    tap: 0,
    epoch: 0,
};

#[test]
fn a_delay_line_holds_samples_back_by_its_delay_across_blocks() {
    let mut line = DelayLine::default();
    let mut memory = [9.0; 4];
    let mut block = [1.0, 2.0, 3.0];
    line.process(&mut memory, KEY, 2, &mut block);
    assert_eq!(block, [0.0, 0.0, 1.0]);
    let mut block = [4.0, 5.0];
    line.process(&mut memory, KEY, 2, &mut block);
    assert_eq!(block, [2.0, 3.0]);
}

#[test]
fn a_zero_delay_passes_samples_through_and_leaves_its_memory() {
    let mut line = DelayLine::default();
    let mut memory = [9.0; 2];
    let mut block = [1.0, 2.0, 3.0];
    line.process(&mut memory, KEY, 0, &mut block);
    assert_eq!((block, memory), ([1.0, 2.0, 3.0], [9.0; 2]));
}
