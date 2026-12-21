#[test]
fn script_scroll_offset_clamps_and_keeps_keyboard_focus() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><head><style>
        #viewport { position:relative; width:100px; height:50px; overflow:scroll; }
        #content { position:absolute; width:100px; height:250px; }
        </style></head><body><input id="command"><div id="viewport"><div id="content"></div></div></body></html>"#,
    );

    document_from_world(&mut world, canvas)
        .get_element_by_id("command")
        .unwrap()
        .focus()
        .unwrap();
    frame(&mut world);

    let (viewport_entity, input_entity) = {
        let doc = document_from_world(&mut world, canvas);
        let viewport = doc.get_element_by_id("viewport").unwrap();
        let input = doc.get_element_by_id("command").unwrap();
        assert_eq!(viewport.set_scroll_offset(Vec2::new(-10.0, 999.0)), Ok(true));
        assert_eq!(viewport.scroll_offset(), Vec2::new(0.0, 200.0));
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(input.entity()));
        (viewport.entity(), input.entity())
    };
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let viewport = doc.get_element(viewport_entity).unwrap();
        assert_eq!(viewport.scroll_offset(), Vec2::new(0.0, 200.0));
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(input_entity));
    }
    let scrolls = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Scroll, UIEventPhase::Update))
        .count();
    assert_eq!(scrolls, 1);

    let stale = Entity::new(viewport_entity.index(), viewport_entity.generation().wrapping_add(1));
    {
        let doc = document_from_world(&mut world, canvas);
        let viewport = doc.get_element(viewport_entity).unwrap();
        assert_eq!(viewport.set_scroll_offset(Vec2::new(0.0, 200.0)), Ok(false));
        let temp = doc.create_element("div").unwrap();
        temp.remove().unwrap();
        assert_eq!(
            temp.set_scroll_offset(Vec2::ZERO),
            Err(UICommandError::StaleGeneration)
        );
    }
    UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
        assert_eq!(
            acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
                world,
                state,
                None,
                canvas,
                Entity::PLACEHOLDER,
                [0.0, 0.0],
            ),
            Err(UICommandError::UnknownElement)
        );
        assert_eq!(
            acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
                world,
                state,
                None,
                canvas,
                stale,
                [0.0, 0.0],
            ),
            Err(UICommandError::StaleGeneration)
        );
    })
    .unwrap();
    frame(&mut world);

    assert_eq!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .filter(|record| record.event.what() == (UIEventId::Scroll, UIEventPhase::Update))
            .count(),
        scrolls
    );
}

#[test]
fn script_scroll_into_view_uses_canonical_scroll_offsets_and_events() {
    use acacia_ui_api::UIScrollAlignment::{Nearest, Start};

    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin:0; padding:0; width:100%; height:100%; }
        #viewport { position:relative; width:100px; height:50px; overflow:scroll; }
        #content { position:absolute; top:0; width:100px; height:250px; }
        #target { position:absolute; top:120px; width:100px; height:20px; }
    </style></head><body><div id="viewport"><div id="content"></div><div id="target"></div></div></body></html>"#,
    );

    let target_entity = {
        let doc = document_from_world(&mut world, canvas);
        let viewport = doc.get_element_by_id("viewport").unwrap();
        let target = doc.get_element_by_id("target").unwrap();
        assert_eq!(target.scroll_into_view(Start, Nearest), Ok(true));
        assert_eq!(viewport.scroll_offset(), Vec2::new(0.0, 120.0));
        target.entity()
    };
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("viewport")
            .unwrap()
            .scroll_offset(),
        Vec2::new(0.0, 120.0)
    );
    let scrolls = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Scroll, UIEventPhase::Update))
        .count();
    assert_eq!(scrolls, 1);

    let stale = Entity::new(target_entity.index(), target_entity.generation().wrapping_add(1));
    {
        let doc = document_from_world(&mut world, canvas);
        let target = doc.get_element(target_entity).unwrap();
        assert_eq!(target.scroll_into_view(Start, Nearest), Ok(false));
        let temp = doc.create_element("div").unwrap();
        temp.remove().unwrap();
        assert_eq!(
            temp.scroll_into_view(Start, Nearest),
            Err(UICommandError::StaleGeneration)
        );
    }
    assert_eq!(
        acacia_ui_mount::dom::ops::scroll_into_view(&mut world, canvas, Entity::PLACEHOLDER, Start, Nearest),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        acacia_ui_mount::dom::ops::scroll_into_view(&mut world, canvas, stale, Start, Nearest),
        Err(UICommandError::StaleGeneration)
    );
    frame(&mut world);

    assert_eq!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .filter(|record| record.event.what() == (UIEventId::Scroll, UIEventPhase::Update))
            .count(),
        scrolls
    );
}
