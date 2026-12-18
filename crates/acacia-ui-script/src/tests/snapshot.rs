// -----------------------------------------------------------------------
// The snapshot pass: what one frame publishes, and when it is news
// -----------------------------------------------------------------------

/// A box holding more than it shows, so it can scroll.
const SCROLLER: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#view { width: 40px; height: 40px; overflow: scroll; }"#,
    r#"#tall { width: 40px; height: 200px; }"#,
    r#"</style></head><body><div id="view"><div id="tall"></div></div></body></html>"#,
);

/// One whole frame: an update and the render that shows it.
const ONE_FRAME: FrameWork = FrameWork {
    update: true,
    render: true,
};

/// Nothing asked for.
const NO_FRAME: FrameWork = FrameWork {
    update: false,
    render: false,
};

/// An on-demand host behind `world`, with the frame every host starts with
/// already taken.
fn on_demand(world: &mut World) -> FrameDemand {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    world.insert_resource(demand.clone());
    demand
}

#[test]
fn the_snapshot_names_the_frame_that_produced_it() {
    let (mut world, _canvas) = world(CONTROLS);
    frame(&mut world);
    frame(&mut world);

    let produced = world.resource::<EngineEventQueue>().frame();
    assert_eq!(produced, 3, "three frames have run");
    assert_eq!(snapshot(&world).frame(), produced);
}

#[test]
fn a_record_carries_the_keys_its_element_has_selected() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view>"#,
        r#"</body></html>"#,
    ));
    let tags = element(&world, canvas, "tags");

    let written = queue(&mut world, |commands| {
        commands.declare_access(tags);
        let keys = [UICollectionKey::integer(3), commands.text_key("amber")];
        commands.set_selected_keys(tags, &keys)
    });
    frame(&mut world);

    assert_eq!(served(&world, written), UICommandResultValueData::None);
    let published = snapshot(&world);
    let record = published.element(tags).expect("the element is declared");
    let keys = published.selected_keys(record);
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], UICollectionKey::integer(3));
    assert_eq!(arena_str(published.arena(), keys[1].text), Some("amber"));
}

#[test]
fn a_record_carries_how_far_its_element_has_scrolled() {
    let (mut world, canvas) = world(SCROLLER);
    let view = element(&world, canvas, "view");

    let scrolled = queue(&mut world, |commands| {
        commands.declare_access(view);
        commands.set_scroll_offset(view, [0.0, 30.0])
    });
    frame(&mut world);

    assert_eq!(served(&world, scrolled), UICommandResultValueData::None);
    let published = snapshot(&world);
    let record = published.element(view).expect("the element is declared");
    assert_eq!([record.scroll_x, record.scroll_y], [0.0, 30.0]);
    assert_eq!(
        record.scroll_extent_y.get(),
        160.0,
        "the content is 160px taller than the box"
    );
}

#[test]
fn a_frame_that_changed_nothing_keeps_what_it_published_and_asks_for_no_frame() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let demand = on_demand(&mut world);

    let read = queue(&mut world, |commands| {
        commands.declare_access(caption);
        commands.get_text(caption)
    });
    frame(&mut world);
    assert_eq!(served_text(&world, read), "old");
    assert_eq!(
        demand.take_work(),
        ONE_FRAME,
        "a retired command is news: whoever queued it reads its result next frame"
    );
    let (documents, arena) = {
        let published = snapshot(&world);
        (published.documents().as_ptr(), published.arena().to_vec())
    };

    frame(&mut world);
    let published = snapshot(&world);
    assert_eq!(
        published.documents().as_ptr(),
        documents,
        "a frame that applied no command and moved no mount keeps the documents \
         it published rather than projecting them again"
    );
    assert_eq!(published.arena(), arena.as_slice());
    assert!(published.command_results().is_empty(), "results do not carry over");
    assert!(published.element(caption).is_some());
    assert_eq!(demand.take_work(), NO_FRAME, "keeping a snapshot is never news");
}
