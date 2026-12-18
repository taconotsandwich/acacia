#[test]
fn popup_commands_open_close_and_refuse_a_foreign_anchor_atomically() {
    const DOC: &str = r#"<!DOCTYPE html><html><body><button id="opener">Open</button><dialog id="dialog"><button id="accept" type="submit">Accept</button></dialog></body></html>"#;
    let (mut world, canvas) = world(DOC);
    let second = add_canvas(&mut world, DOC, -1);
    let dialog = element(&world, canvas, "dialog");
    let anchor = element(&world, canvas, "opener");
    let foreign = element(&world, second, "opener");
    let rejected = queue(&mut world, |commands| {
        commands.open_popup(dialog, Some(foreign))
    });
    frame(&mut world);
    assert_eq!(refused(&world, rejected), UICommandError::UnknownElement);
    assert!(world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .popups
        .is_empty());

    let opened = queue(&mut world, |commands| {
        commands.open_popup(dialog, Some(anchor))
    });
    frame(&mut world);
    assert_eq!(served(&world, opened), UICommandResultValueData::None);
    assert_eq!(
        world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .popups
            .iter()
            .count(),
        1
    );
    assert!(world
        .resource::<UIDocumentStore>()
        .get(second)
        .unwrap()
        .popups
        .is_empty());

    let closed = queue(&mut world, |commands| commands.close_popup(dialog));
    frame(&mut world);
    assert_eq!(served(&world, closed), UICommandResultValueData::None);
    assert!(world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .popups
        .is_empty());
    frame(&mut world);
    assert!(world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .popups
        .is_empty());
}
