// What a surface reports as a source loads, shows, and is replaced. Included
// rather than a module of its own, following `transport.rs`: the helpers these
// tests share live in the parent file.

/// Every event a surface raises, in order, with the source it is about.
fn raised(world: &World) -> Vec<(u32, VideoEventKind)> {
    world
        .resource::<VideoState>()
        .events
        .iter()
        .map(|event| (event.generation, event.kind.clone()))
        .collect()
}

/// The lifecycle a game hears for one source: it began loading, it started, and
/// it showed something -- and the last two are distinct, because a transport
/// that is running with nothing to show is not the same as a picture.
#[test]
fn a_loading_source_reports_itself_before_it_shows_anything() {
    let video = write_temp_video("lifecycle");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    update_until(&mut world, |world| {
        raised(world)
            .iter()
            .any(|(_, kind)| matches!(kind, VideoEventKind::Ready))
    });

    let events = raised(&world);
    let kinds: Vec<&VideoEventKind> = events.iter().map(|(_, kind)| kind).collect();
    assert_eq!(kinds.first(), Some(&&VideoEventKind::SourceLoading));
    let started = kinds
        .iter()
        .position(|kind| matches!(kind, VideoEventKind::Started))
        .expect("the transport started");
    let ready = kinds
        .iter()
        .position(|kind| matches!(kind, VideoEventKind::Ready))
        .expect("a frame arrived");
    assert!(
        started < ready,
        "autoplay runs before the first frame lands: {kinds:?}"
    );
    assert!(
        events.iter().all(|(generation, _)| *generation == 1),
        "one source, so every event is about the first: {events:?}"
    );

    std::fs::remove_file(video).ok();
}

/// A source change tears one clip down and stands another up, and the two
/// halves are told apart by the number they carry rather than by their order in
/// a queue a game drains a frame later.
#[test]
fn replacing_a_source_ends_one_generation_and_begins_the_next() {
    let first = write_temp_video("lifecycle-first");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        first.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        raised(world)
            .iter()
            .any(|(_, kind)| matches!(kind, VideoEventKind::Ready))
    });
    let queued = world.resource::<VideoState>().events.len();
    world
        .resource_mut::<VideoState>()
        .events
        .drain_front(queued);

    let second = write_temp_video("lifecycle-second");
    reload_document(
        &mut world,
        entity,
        &format!(
            "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
            second.to_string_lossy()
        ),
    );
    update_until(&mut world, |world| {
        raised(world)
            .iter()
            .any(|(_, kind)| matches!(kind, VideoEventKind::SourceLoading))
    });

    let events = raised(&world);
    assert_eq!(
        events.first(),
        Some(&(1, VideoEventKind::SourceReplaced)),
        "the clip that ended is the one that was playing: {events:?}"
    );
    assert!(
        events.contains(&(2, VideoEventKind::SourceLoading)),
        "the clip that began is the surface's second: {events:?}"
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}

/// A source that fails never showed anything, so nothing was replaced -- the
/// failure already said why the surface is blank.
#[test]
fn a_source_that_never_loaded_replaces_nothing() {
    let video = std::env::temp_dir().join(format!(
        "acacia-video-ui-lifecycle-missing-{}.webm",
        acacia_core::AssetId::new()
    ));
    std::fs::remove_file(&video).ok();
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    let events = raised(&world);
    assert!(
        !events
            .iter()
            .any(|(_, kind)| matches!(kind, VideoEventKind::SourceReplaced)),
        "nothing was showing to lose: {events:?}"
    );
    assert!(events
        .iter()
        .any(|(generation, kind)| *generation == 0 && matches!(kind, VideoEventKind::Error(_))));
}
