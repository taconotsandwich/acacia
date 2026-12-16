use super::*;

#[test]
fn child_options_reach_each_selected_child() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            buses: vec![AudioBusConfig {
                name: "Footsteps".into(),
                id: Some(1),
                ..Default::default()
            }],
            ..Default::default()
        },
        256,
    );
    leaf(&mut h, "stone", 0.25);
    let mut stone = definition(Instrument::Single { clip: "stone".into() });
    stone.parameters = vec![
        surface(),
        AudioEventParameterInfo {
            name: "weight".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.0,
            },
            flags: AudioEventParameterFlags::empty(),
        },
    ];
    asset(&mut h, "stone", stone);
    let mut switch = container();
    switch.child.parameters = [("weight".to_string(), 0.75)].into_iter().collect();
    switch.child.inherit_parameters = true;
    switch.child.inherit_bus = true;
    switch.cases[0].event = "stone".into();
    let mut event = switching(switch);
    event.bus = "Footsteps".into();
    let root = begin(&mut h, event);
    select(&mut h, root, "stone");
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter(child, "weight"), Some(0.75));
    assert_eq!(h.events.instance(child).unwrap().bus(), "Footsteps");
    assert_eq!(h.events.parameter_label(child, "surface"), Some("stone"));
}

#[test]
fn a_stable_label_costs_what_a_nested_parent_costs() {
    let mut nested = harness();
    let root = begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "grass".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    assert!(nested.events.child(root).unwrap().is_some());
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut h = harness();
    let (root, child) = playing(&mut h);
    h.render(64);
    h.tick();
    h.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(stable.allocations, idle.allocations);
    assert_eq!(h.events.child(root).unwrap(), Some(child));
}
