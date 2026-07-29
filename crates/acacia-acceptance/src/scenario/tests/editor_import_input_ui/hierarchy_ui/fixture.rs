use std::path::Path;

use crate::{identify_fixture_source, FixtureIdentity, FixtureSourceKind, FixtureWorkspace};

pub(super) const FIXTURE_NAME: &str = "c9_hierarchy_ui";
pub(super) const WORLD_ID: &str = "92000000-0000-4000-8000-000000000001";
pub(super) const WORLD_ROOT_ID: &str = "92000000-0000-4000-8000-000000000010";
pub(super) const CAMERA_ID: &str = "92000000-0000-4000-8000-000000000011";
pub(super) const WORLD_CHILD_ID: &str = "92000000-0000-4000-8000-000000000012";
pub(super) const SPRITE_ID: &str = "92000000-0000-4000-8000-000000000020";

pub(super) struct HierarchyUiFixture {
    identity: FixtureIdentity,
    workspace: FixtureWorkspace,
}

impl HierarchyUiFixture {
    pub(super) fn copy() -> Self {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .expect("capture immutable C9 hierarchy UI fixture identity");
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).expect("copy C9 hierarchy UI fixture");
        Self {
            identity,
            workspace,
        }
    }

    pub(super) fn working_root(&self) -> &Path {
        self.workspace.working_root()
    }

    pub(super) fn finish(self) {
        let Self {
            identity,
            workspace,
        } = self;
        let scenario_root = workspace.scenario_root().to_owned();
        workspace
            .remove()
            .expect("remove isolated C9 hierarchy UI workspace");
        assert!(!scenario_root.exists());
        identity
            .validate_current_source()
            .expect("C9 hierarchy UI source must remain byte-for-byte immutable");
    }
}
