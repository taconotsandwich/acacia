#[test]
fn popup_commands_open_close_and_refuse_a_foreign_anchor_atomically() {
    const DOC: &str = r#"<!DOCTYPE html><html><body><button id="opener">Open</button><dialog id="dialog"><button id="accept" type="submit">Accept</button></dialog></body></html>"#;
    let (mut world, canvas) = world(DOC);
    let second = add_canvas(&mut world, DOC, -1);
    let foreign = element(&world, second, "opener");

    {
        let doc = document_from_world(&mut world, canvas);
        let dialog = doc.get_element_by_id("dialog").unwrap();
        assert_eq!(
            show_popover_at(&dialog, Some(foreign)),
            Err(UICommandError::UnknownElement)
        );
        assert_eq!(
            show_modal_at(&dialog, Some(foreign)),
            Err(UICommandError::UnknownElement)
        );
    }
    frame(&mut world);
    assert!(
        world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .popups
            .is_empty()
    );

    {
        let doc = document_from_world(&mut world, canvas);
        let dialog = doc.get_element_by_id("dialog").unwrap();
        let anchor = doc.get_element_by_id("opener").unwrap();
        assert_eq!(show_popover_at(&dialog, Some(anchor.entity())), Ok(true));
    }
    frame(&mut world);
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
    assert!(
        world
            .resource::<UIDocumentStore>()
            .get(second)
            .unwrap()
            .popups
            .is_empty()
    );

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("dialog")
            .unwrap()
            .close(),
        Ok(true)
    );
    frame(&mut world);
    assert!(
        world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .popups
            .is_empty()
    );

    {
        let doc = document_from_world(&mut world, canvas);
        let dialog = doc.get_element_by_id("dialog").unwrap();
        let anchor = doc.get_element_by_id("opener").unwrap();
        assert_eq!(show_modal_at(&dialog, Some(anchor.entity())), Ok(true));
    }
    frame(&mut world);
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

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("dialog")
            .unwrap()
            .close(),
        Ok(true)
    );
    frame(&mut world);
    assert!(
        world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .popups
            .is_empty()
    );
}
