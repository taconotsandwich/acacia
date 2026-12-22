// A script reaching a surface from the UI element presenting it. Included
// rather than a module of its own, following `transport.rs`: the helpers these
// tests share live in the parent file.

/// A script holds the element, and the element is what finds its surface: the
/// one its events name, whether or not the element carries an id. An element
/// that is not a `<video>` presents nothing.
#[test]
fn a_script_reaches_a_surface_from_the_element_presenting_it() {
    let (mut world, entity) =
        world_with_video("<div><Video id=\"intro\"/><Video class=\"unnamed\"/><div id=\"plain\"/></div>");
    acacia_ui_mount::ui_extension_system(&mut world);

    // Out of the world for the document's borrow of it, the way a script
    // holds the resource beside the document it reads.
    let mut state = world.remove_resource::<VideoState>().expect("video state");
    let document = acacia_ui_mount::engine::document_from_world(&mut world, entity);

    let intro = document.get_element_by_id("intro").expect("the markup names it");
    let surface = crate::VideoSurface::of(&mut state, &intro).expect("a <video> presents a surface");
    assert_eq!(surface.token(), VideoSurfaceId::authored(entity, "intro").token());

    let unnamed = document.query_selector(".unnamed").expect("the markup holds it");
    let surface = crate::VideoSurface::of(&mut state, &unnamed).expect("an element without an id presents one too");
    assert!(!surface.id().is_stable(), "it is keyed by where it sits");
    assert_ne!(surface.token(), VideoSurfaceId::authored(entity, "intro").token());

    let plain = document.get_element_by_id("plain").expect("the markup names it");
    assert!(crate::VideoSurface::of(&mut state, &plain).is_none());
}

/// The surface exists once the video system has seen the element, so an
/// element it has not reached yet presents nothing.
#[test]
fn an_element_the_video_system_has_not_reached_presents_nothing() {
    let (mut world, entity) = world_with_video("<div><Video id=\"intro\"/></div>");

    let mut state = world.remove_resource::<VideoState>().expect("video state");
    let document = acacia_ui_mount::engine::document_from_world(&mut world, entity);

    let intro = document.get_element_by_id("intro").expect("the markup names it");
    assert!(crate::VideoSurface::of(&mut state, &intro).is_none());
}
