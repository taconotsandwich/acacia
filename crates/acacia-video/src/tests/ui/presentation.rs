// How a surface's picture is placed in its box, driven from the document.
// Included rather than a module of its own, following `transport.rs`: the
// helpers these tests share live in the parent file.

/// The presentation is the one part of a `<video>` that means something before
/// there is anything to present, so the surface takes it whether or not the
/// source ever loads.
#[test]
fn the_authored_fit_and_position_reach_a_surface_with_no_source() {
    let markup =
        "<Panel><Video id=\"intro\" object-fit=\"cover\" object-position=\"left top\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);

    let id = VideoSurfaceId::authored(entity, "intro");
    let presentation = world.resource::<VideoState>().presentation(&id);
    assert_eq!(presentation.fit(), VideoFit::Cover);
    assert_eq!(presentation.alignment(), [0.0, 0.0]);
}

/// The same rule the transport follows, and for the same reason: markup that
/// has not changed must not undo a call a game made. Re-applying it every frame
/// would make `SetFit` a suggestion rather than a contract.
#[test]
fn a_fit_set_from_code_survives_markup_that_did_not_change() {
    let markup = "<Panel><Video id=\"intro\" object-fit=\"cover\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);

    let id = VideoSurfaceId::authored(entity, "intro");
    world
        .resource_mut::<VideoState>()
        .surface(id.token())
        .expect("the document holds it")
        .set_fit(VideoFit::Native);
    ui_video_system(&mut world);

    assert_eq!(
        world.resource::<VideoState>().presentation(&id).fit(),
        VideoFit::Native
    );
}

/// The author changing it is the edge, so the document wins again the moment it
/// says something new -- including when what it says is nothing, which is a
/// change back to the default rather than silence.
#[test]
fn the_document_wins_again_when_the_author_changes_it() {
    let markup = "<Panel><Video id=\"intro\" object-fit=\"cover\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);
    let id = VideoSurfaceId::authored(entity, "intro");

    reload_document(
        &mut world,
        entity,
        "<Panel><Video id=\"intro\" object-fit=\"none\"/></Panel>",
    );
    ui_video_system(&mut world);
    assert_eq!(
        world.resource::<VideoState>().presentation(&id).fit(),
        VideoFit::Native
    );

    reload_document(&mut world, entity, "<Panel><Video id=\"intro\"/></Panel>");
    ui_video_system(&mut world);
    assert_eq!(
        world.resource::<VideoState>().presentation(&id).fit(),
        VideoFit::Contain,
        "an attribute the author removed is back to the default"
    );
}
