#[test]
fn radio_and_progress_values_match_across_direct_and_binding_commands() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><body><form><input id="a" type="radio" name="g" checked><input id="b" type="radio" name="g" acacia-bind-checked="chosen"></form><input id="standalone" type="radio" checked><input id="other" type="radio" checked><progress id="bar" max="10" acacia-bind-value="work"></progress></body></html>"#,
    );
    let a = element(&world, canvas, "a");
    let b = element(&world, canvas, "b");
    let bar = element(&world, canvas, "bar");
    let standalone = element(&world, canvas, "standalone");
    let other = element(&world, canvas, "other");
    let document_instance = collection_instance(&world, canvas);
    let (write, number, chosen, old, lone, another) = queue(&mut world, |commands| {
        commands.set_binding(
            document_instance,
            UIBindingId::from_name("chosen"),
            UIValue::boolean(true),
        );
        commands.set_binding(
            document_instance,
            UIBindingId::from_name("work"),
            UIValue::number(5.0),
        );
        (
            commands.set_number(bar, 100.0),
            commands.get_number(bar),
            commands.get_checked(b),
            commands.get_checked(a),
            commands.get_checked(standalone),
            commands.get_checked(other),
        )
    });
    frame(&mut world);
    assert_eq!(served(&world, write), UICommandResultValueData::None);
    assert!(served_bool(&world, chosen));
    assert!(!served_bool(&world, old));
    assert!(served_bool(&world, lone));
    assert!(served_bool(&world, another));
    assert_eq!(served_value(&world, number), UIValueData::Number(10.0));
}
