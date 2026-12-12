use super::*;

/// A canonical directory under the system temporary directory, removed with the
/// returned guard when the test ends.
fn root(tag: &str) -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::Builder::new()
        .prefix(&format!("acacia-fs-policy-{tag}-"))
        .tempdir()
        .expect("create the test root");
    let dir = std::fs::canonicalize(scratch.path()).expect("canonicalize the test root");
    (scratch, dir)
}

fn file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, b"clip").expect("write the test file");
    path
}

#[test]
fn nothing_is_readable_by_default() {
    let (_dir_scratch, dir) = root("default");
    let clip = file(&dir, "clip.webm");
    assert_eq!(
        FilesystemSources::deny_all().resolve(&clip.to_string_lossy()),
        None,
        "a build that approves no root reads no file"
    );
    assert_eq!(FilesystemSources::default(), FilesystemSources::deny_all());
}

#[test]
fn an_approved_root_admits_what_is_under_it() {
    let (_dir_scratch, dir) = root("approved");
    let clip = file(&dir, "clip.webm");
    let nested = dir.join("shots");
    std::fs::create_dir_all(&nested).expect("create the nested directory");
    let deep = file(&nested, "take.webm");

    let policy = FilesystemSources::deny_all().allow_root(&dir);
    assert_eq!(
        policy.resolve(&clip.to_string_lossy()),
        Some(std::fs::canonicalize(&clip).expect("canonicalize"))
    );
    assert_eq!(
        policy.resolve(&deep.to_string_lossy()),
        Some(std::fs::canonicalize(&deep).expect("canonicalize"))
    );
}

/// Approving `/media` must not admit `/media-private`. A string prefix would.
#[test]
fn a_sibling_whose_name_starts_the_same_is_not_inside() {
    let (_dir_scratch, dir) = root("sibling");
    let inside = dir.join("keep");
    let beside = dir.join("keep-private");
    std::fs::create_dir_all(&inside).expect("create");
    std::fs::create_dir_all(&beside).expect("create");
    let outside = file(&beside, "clip.webm");

    let policy = FilesystemSources::deny_all().allow_root(&inside);
    assert_eq!(policy.resolve(&outside.to_string_lossy()), None);
}

/// `..` is folded away before the comparison, so a path that climbs out of an
/// approved root is refused rather than admitted by the text it was written as.
#[test]
fn a_path_that_climbs_out_of_a_root_is_refused() {
    let (_dir_scratch, dir) = root("climb");
    let inside = dir.join("in");
    std::fs::create_dir_all(&inside).expect("create");
    let outside = file(&dir, "outside.webm");
    let escape = inside.join("..").join("outside.webm");

    let policy = FilesystemSources::deny_all().allow_root(&inside);
    assert_eq!(policy.resolve(&escape.to_string_lossy()), None);
    assert!(
        outside.exists(),
        "the file it was reaching for is really there, so only the policy refused it"
    );
}

/// A missing file inside an approved root resolves, so the author is told it
/// is missing rather than told the policy refused it.
#[test]
fn a_missing_file_inside_a_root_is_still_the_root_s() {
    let (_dir_scratch, dir) = root("missing");
    let policy = FilesystemSources::deny_all().allow_root(&dir);
    let absent = dir.join("never-written.webm");
    assert!(!absent.exists());
    assert_eq!(policy.resolve(&absent.to_string_lossy()), Some(absent.clone()));
    let outside = std::env::temp_dir().join("acacia-fs-policy-elsewhere.webm");
    assert_eq!(policy.resolve(&outside.to_string_lossy()), None);
}

#[test]
fn a_root_is_recorded_once_however_it_is_spelled() {
    let (_dir_scratch, dir) = root("dedupe");
    let policy = FilesystemSources::deny_all()
        .allow_root(&dir)
        .allow_root(dir.join("."))
        .allow_root(dir.join("sub").join(".."));
    assert_eq!(policy.roots(), &[dir]);
}

#[test]
fn the_refusal_says_which_of_the_two_reasons_it_was() {
    let (_dir_scratch, dir) = root("refusal");
    assert!(
        FilesystemSources::deny_all()
            .refusal("clip.webm")
            .contains("no root is approved")
    );
    let message = FilesystemSources::deny_all()
        .allow_root(&dir)
        .refusal("/elsewhere/clip.webm");
    assert!(message.contains("no approved root contains it"));
    assert!(message.contains(&dir.display().to_string()));
}

/// A relative `src` is resolved against the working directory, so it is inside
/// a root or outside one on the same terms an absolute path is.
#[test]
fn a_relative_path_is_answered_against_the_working_directory() {
    let cwd = std::env::current_dir().expect("a working directory");
    let policy = FilesystemSources::deny_all().allow_root(&cwd);
    assert_eq!(
        policy.resolve("Cargo.toml"),
        Some(std::fs::canonicalize(cwd.join("Cargo.toml")).unwrap_or_else(|_| cwd.join("Cargo.toml")))
    );
    assert_eq!(policy.resolve("../outside-the-tree.webm"), None);
}

// The project setting. What these hold to is that a root reaches the state a
// `<video>` is answered from, and that a malformed one stops the load rather
// than silently approving something.

/// Read the setting and apply it to a world, the way the settings pipeline
/// does: prepare against the world, then run the prepared closure.
fn apply(world: &mut World, roots: &[&str]) -> Result<(), SettingsError> {
    let mut table = Table::new();
    table.insert(
        "roots".to_string(),
        Value::Array(roots.iter().map(|root| Value::String((*root).to_string())).collect()),
    );
    let settings = VideoFilesystemSettings::from_value_table(&table)?;
    let prepared = settings.prepare_apply(world)?;
    prepared(world);
    Ok(())
}

fn world_with_state() -> World {
    let mut world = World::new();
    world.insert_resource(VideoState::new());
    world
}

#[test]
fn an_authored_root_is_what_a_video_is_answered_from() {
    let (_dir_scratch, dir) = root("setting");
    let clip = file(&dir, "clip.webm");
    let mut world = world_with_state();
    assert_eq!(
        world
            .resource::<VideoState>()
            .filesystem_sources()
            .resolve(&clip.to_string_lossy()),
        None,
        "nothing is approved before the setting is read"
    );

    apply(&mut world, &[&dir.to_string_lossy()]).expect("a directory is a root");

    assert_eq!(
        world
            .resource::<VideoState>()
            .filesystem_sources()
            .resolve(&clip.to_string_lossy()),
        Some(std::fs::canonicalize(&clip).expect("canonicalize"))
    );
}

/// A project that ships the file but names nothing in it reads nothing, which
/// is the same answer as shipping no file at all.
#[test]
fn a_setting_that_names_no_root_approves_none() {
    let (_dir_scratch, dir) = root("setting-empty");
    let clip = file(&dir, "clip.webm");
    let mut world = world_with_state();
    apply(&mut world, &[]).expect("an empty list is a valid policy");
    assert_eq!(
        world
            .resource::<VideoState>()
            .filesystem_sources()
            .resolve(&clip.to_string_lossy()),
        None
    );
    assert!(
        VideoFilesystemSettings::from_value_table(&Table::new())
            .expect("an absent list is the same policy")
            .roots()
            .is_empty()
    );
}

/// The empty path resolves to the working directory, so approving it would
/// approve everything the game was started in. It is a mistake rather than a
/// policy, and it stops the load.
#[test]
fn the_empty_path_is_not_a_root() {
    let mut world = world_with_state();
    let error = apply(&mut world, &[""]).expect_err("the empty path is refused");
    assert!(
        error.to_string().contains("working directory"),
        "the refusal says what an empty root would have approved: {error}"
    );
    assert!(
        world.resource::<VideoState>().filesystem_sources().roots().is_empty(),
        "a refused setting approves nothing"
    );
}

#[test]
fn a_root_that_is_not_a_path_is_refused() {
    let mut table = Table::new();
    table.insert("roots".to_string(), Value::Array(vec![Value::Integer(7)]));
    assert!(VideoFilesystemSettings::from_value_table(&table).is_err());

    let mut table = Table::new();
    table.insert("roots".to_string(), Value::String("media".to_string()));
    assert!(
        VideoFilesystemSettings::from_value_table(&table).is_err(),
        "one path is not an array of them"
    );
}

/// The setting composes with a host that approved a root of its own, so which
/// of the two runs first does not decide what is readable.
#[test]
fn the_setting_adds_to_a_root_the_host_approved() {
    let (_host_scratch, host) = root("setting-host");
    let (_authored_scratch, authored) = root("setting-authored");
    let host_clip = file(&host, "clip.webm");
    let authored_clip = file(&authored, "clip.webm");

    let mut world = world_with_state();
    world.resource_mut::<VideoState>().allow_filesystem_root(&host);
    apply(&mut world, &[&authored.to_string_lossy()]).expect("a directory is a root");

    let sources = world.resource::<VideoState>();
    let sources = sources.filesystem_sources();
    assert!(sources.resolve(&host_clip.to_string_lossy()).is_some());
    assert!(sources.resolve(&authored_clip.to_string_lossy()).is_some());
}
