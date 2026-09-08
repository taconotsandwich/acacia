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
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        let index = state.resolve(viewport).unwrap();
        assert_eq!(state.nodes[index as usize].scroll_offset, [0.0, 120.0]);
    }
    let scrolls = world
        .resource::<UiActionStream>()
        .iter()
        .filter(|record| record.event.kind == UiActionKind::Scroll)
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
            .resource::<UiActionStream>()
            .iter()
            .filter(|record| record.event.kind == UiActionKind::Scroll)
            .count(),
        scrolls
    );
}
