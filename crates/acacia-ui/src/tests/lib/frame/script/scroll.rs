#[test]
fn script_scroll_offset_clamps_and_keeps_keyboard_focus() {
    let (mut world, canvas) = world(
        r#"<html><head><style>
        #viewport { position:relative; width:100px; height:50px; overflow:scroll; }
        #content { position:absolute; width:100px; height:250px; }
        </style></head><body><input id="command"><div id="viewport"><div id="content"></div></div></body></html>"#,
    );
    let viewport = element(&world, canvas, "viewport");
    let input = element(&world, canvas, "command");
    queue(&mut world, |commands| commands.focus(input));
    frame(&mut world);
    let scroll = queue(&mut world, |commands| commands.set_scroll_offset(viewport, [-10.0, 999.0]));
    frame(&mut world);
    assert_eq!(served(&world, scroll), UiCommandResultValueData::None);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let index = state.resolve(viewport).unwrap();
        assert_eq!(
            state.view().live_node(index).unwrap().state().scroll_offset,
            [0.0, 200.0]
        );
        assert_eq!(state.focused_node, Some(state.resolve(input).unwrap()));
    }
    let scrolls = world.resource::<acacia_events::EngineEventQueue>().ui_actions().iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update)).count();
    assert_eq!(scrolls, 1);
    let (again, gone, stale) = queue(&mut world, |commands| (
        commands.set_scroll_offset(viewport, [0.0, 200.0]),
        commands.set_scroll_offset(UiElementId::NONE, [0.0, 0.0]),
        commands.set_scroll_offset(UiElementId::new(viewport.slot, viewport.generation + 1), [0.0, 0.0]),
    ));
    frame(&mut world);
    assert_eq!(served(&world, again), UiCommandResultValueData::None);
    assert_eq!(refused(&world, gone), UiCommandError::UnknownElement);
    assert_eq!(refused(&world, stale), UiCommandError::StaleGeneration);
    assert_eq!(world.resource::<acacia_events::EngineEventQueue>().ui_actions().iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update)).count(), scrolls);
}

#[test]
fn script_scroll_into_view_uses_canonical_scroll_offsets_and_events() {
    use acacia_ui_api::UiScrollAlignment::{Nearest, Start};
    let (mut world, canvas) = world(
        r#"<html><head><style>
        html, body { margin:0; padding:0; width:100%; height:100%; }
        #viewport { position:relative; width:100px; height:50px; overflow:scroll; }
        #content { position:absolute; top:0; width:100px; height:250px; }
        #target { position:absolute; top:120px; width:100px; height:20px; }
    </style></head><body><div id="viewport"><div id="content"></div><div id="target"></div></div></body></html>"#,
    );
    let viewport = element(&world, canvas, "viewport");
    let target = element(&world, canvas, "target");
    let scroll = queue(&mut world, |commands| {
        commands.scroll_into_view(target, Start, Nearest)
    });
    frame(&mut world);
    assert_eq!(served(&world, scroll), UiCommandResultValueData::None);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let index = state.resolve(viewport).unwrap();
        assert_eq!(
            state.view().live_node(index).unwrap().state().scroll_offset,
            [0.0, 120.0]
        );
    }
    let scrolls = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update))
        .count();
    assert_eq!(scrolls, 1);

    let (again, gone, stale) = queue(&mut world, |commands| {
        (
            commands.scroll_into_view(target, Start, Nearest),
            commands.scroll_into_view(UiElementId::NONE, Start, Nearest),
            commands.scroll_into_view(
                UiElementId::new(target.slot, target.generation.wrapping_add(1)),
                Start,
                Nearest,
            ),
        )
    });
    frame(&mut world);
    assert_eq!(served(&world, again), UiCommandResultValueData::None);
    assert_eq!(refused(&world, gone), UiCommandError::UnknownElement);
    assert_eq!(refused(&world, stale), UiCommandError::StaleGeneration);
    assert_eq!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update))
            .count(),
        scrolls
    );
}
