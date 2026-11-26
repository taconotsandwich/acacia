//! Entering Play runs every linked package's play setup, for the project being
//! played and the user paths the host names, and a setup that fails stops the
//! entry.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use crate::full::play_setup::{PLAY_SETUP_HOOKS, PlaySetup};

use super::*;

/// The marker a project carries to have the fixture setup refuse it.
const REFUSE: &str = "refuse-play-setup";

static SEEN: Mutex<Vec<(PathBuf, Option<PathBuf>)>> = Mutex::new(Vec::new());

#[linkme::distributed_slice(PLAY_SETUP_HOOKS)]
static FIXTURE: fn(&mut App, &PlaySetup<'_>) -> Result<(), PlayError> = fixture;

fn fixture(_app: &mut App, setup: &PlaySetup<'_>) -> Result<(), PlayError> {
    if setup.project_root.join(REFUSE).exists() {
        return Err(PlayError::backend("the fixture setup refuses this project"));
    }
    SEEN.lock().unwrap_or_else(PoisonError::into_inner).push((
        setup.project_root.to_owned(),
        setup.user_paths.map(|paths| paths.data_dir().to_owned()),
    ));
    Ok(())
}

#[test]
fn enter_runs_the_linked_play_setup_for_the_played_project() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering2d"], "");
    let user = tempfile::tempdir().unwrap();
    let user_paths = AcaciaPaths::from_root(user.path());
    let data_dir = user_paths.data_dir().to_owned();
    let mut backend = RuntimePlayBackend::new().with_user_paths(user_paths);

    backend.enter(&two_root_world(), project.path()).unwrap();

    assert!(
        SEEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&(project.path().to_owned(), Some(data_dir))),
        "Play must run the linked setup with the project and the host's user paths"
    );
}

#[test]
fn a_play_setup_that_fails_stops_the_entry() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering2d"], "");
    std::fs::write(project.path().join(REFUSE), "").unwrap();
    let mut backend = RuntimePlayBackend::new();

    let error = backend
        .enter(&two_root_world(), project.path())
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("the fixture setup refuses this project"),
        "{error}"
    );
    assert!(!backend.is_active());
}
