// The filesystem source policy, seen from a `<video>`. The rule it holds to is
// stated on `crate::filesystem`.

/// One `<video>` naming `path`, in a world whose policy is `sources`.
fn sandboxed(path: &std::path::Path, sources: crate::FilesystemSources) -> World {
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        path.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    world
        .resource_mut::<VideoState>()
        .set_filesystem_sources(sources);
    acacia_ui_mount::ui_extension_system(&mut world);
    world
}

/// The one failure this world reported, or nothing.
fn refusal(world: &World) -> Option<String> {
    world
        .resource::<VideoState>()
        .events
        .iter()
        .find_map(|event| match &event.kind {
            VideoEventKind::Error(error) => Some(error.message().to_string()),
            _ => None,
        })
}

/// A default world reads no file, however ordinary the file is: the fallback
/// is opened by a host approving a root, not by a path being valid.
#[test]
fn a_path_no_root_covers_is_refused_rather_than_read() {
    let video = write_temp_video("sandbox-denied");
    let world = sandboxed(&video, crate::FilesystemSources::deny_all());

    assert!(
        world.resource::<VideoState>().sessions.is_empty(),
        "nothing was opened"
    );
    let message = refusal(&world).expect("the refusal is reported");
    assert!(
        message.contains("no root is approved"),
        "the message says the build reads no files, but was: {message}"
    );
    assert!(
        video.exists(),
        "the file is really there, so only the policy refused it"
    );
    std::fs::remove_file(video).ok();
}

/// The same file, under an approved root, plays. Same world, same path: the
/// policy is the only difference between this test and the one above.
#[test]
fn a_path_inside_an_approved_root_plays() {
    let video = write_temp_video("sandbox-allowed");
    let mut world = sandboxed(
        &video,
        crate::FilesystemSources::deny_all().allow_root(std::env::temp_dir()),
    );

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });
    assert_eq!(refusal(&world), None, "nothing was refused");
    std::fs::remove_file(video).ok();
}

/// A root that does not cover the file names itself in the refusal, so an
/// author reading the message can see which directories were on the list.
#[test]
fn a_root_that_does_not_cover_it_is_named_in_the_refusal() {
    let video = write_temp_video("sandbox-elsewhere");
    let root = std::env::temp_dir().join(format!(
        "acacia-video-sandbox-root-{}",
        acacia_core::AssetId::new()
    ));
    std::fs::create_dir_all(&root).expect("create the approved root");
    let world = sandboxed(
        &video,
        crate::FilesystemSources::deny_all().allow_root(&root),
    );

    assert!(world.resource::<VideoState>().sessions.is_empty());
    let message = refusal(&world).expect("the refusal is reported");
    assert!(
        message.contains("no approved root contains it"),
        "but was: {message}"
    );
    assert!(
        message.contains(&root.display().to_string()),
        "the approved root is named, but the message was: {message}"
    );
    std::fs::remove_dir_all(root).ok();
    std::fs::remove_file(video).ok();
}

/// A catalog key is not a filesystem read, so the policy has nothing to say
/// about one: an imported clip plays in a world that approves no root at all.
#[test]
fn a_catalog_key_is_untouched_by_the_policy() {
    let key = "project://assets/videos/sandbox-catalog.webm";
    let markup = format!("<Panel><Video src=\"{key}\" autoplay=\"true\"/></Panel>");
    let (mut world, _) = world_with_video(&markup);
    world
        .resource_mut::<VideoState>()
        .set_filesystem_sources(crate::FilesystemSources::deny_all());
    install_catalog_video(&mut world, key, acacia_core::AssetId::new(), WEBM);

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });
    assert_eq!(refusal(&world), None);
}
