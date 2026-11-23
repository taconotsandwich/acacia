use super::*;

#[test]
fn nesting_does_not_depend_on_the_block_size() {
    fn rendered(block: usize) -> Vec<f32> {
        let mut h = Harness::new(4096);
        leaf(&mut h, "low", LOW);
        tone(&mut h, "high", 1_000, HIGH);
        asset(&mut h, "blend", blend());
        begin(
            &mut h,
            named("root", multi(SelectionMode::Random, &[], &["blend"])),
        );
        h.tick();
        let mut output = Vec::new();
        while output.len() < 2 * 4_096 {
            output.extend(h.render(block));
            h.tick();
        }
        output.truncate(2 * 4_096);
        output
    }
    let expected = rendered(1024);
    level(&expected[..2 * 1_000], BLEND);
    level(&expected[2 * 1_000..], LOW);
    for block in [32, 64, 128, 480] {
        assert_eq!(rendered(block), expected, "block {block}");
    }
}

#[test]
fn a_playing_tree_ticks_as_cheaply_as_a_nested_parent() {
    let mut nested = harness();
    begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "low".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut h = harness();
    asset(&mut h, "blend", blend());
    begin(
        &mut h,
        named("root", multi(SelectionMode::Random, &[], &["blend"])),
    );
    h.tick();
    h.render(64);
    h.tick();
    h.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(stable.allocations, idle.allocations);
    level(&h.render(64), BLEND);
}
