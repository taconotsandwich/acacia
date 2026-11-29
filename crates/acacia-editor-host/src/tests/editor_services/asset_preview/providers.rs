//! One preview provider in the running editor through each backend: built from
//! source, loaded, and asked through the same calls the running editor makes.

use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

use crate::managed_editor::{
    ExtensionProvider,
    fixture::{MANAGED_TEST_LOCK, build_fixture_assembly, managed_editor_dir},
};
use acacia_editor::project::{BuildCancelHandle, BuildScriptsParams};

use super::*;

#[derive(Clone, Copy)]
enum Backend {
    CoreClr,
    Rust,
}

/// A project whose editor code declares the provider, with its code loaded.
struct ProviderFixture {
    services: Rc<EditorServices>,
    assembly: Option<PathBuf>,
    log: PathBuf,
    _build: tempfile::TempDir,
    _project: tempfile::TempDir,
    _lock: MutexGuard<'static, ()>,
}

impl ProviderFixture {
    fn new(backend: Backend) -> Self {
        crate::initialize_editor_registry();
        let lock = MANAGED_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // Loading a project runs the managed declaration producer on either
        // backend, so both need the managed editor.
        let managed_editor = managed_editor_dir();
        let project = tempfile::tempdir().unwrap();
        let build = tempfile::tempdir().unwrap();
        let log = project.path().join("calls.txt");
        let log_path = format!("{log:?}");
        let mut manifest =
            "[project]\nname = \"previews\"\n[engine.packages]\nenabled = []\n".to_owned();
        let assembly = match backend {
            Backend::CoreClr => {
                let source = include_str!("provider_fixture.cs").replace("__LOG_PATH__", &log_path);
                Some(build_fixture_assembly(
                    &managed_editor,
                    build.path(),
                    &[("SwatchPreview.cs", &source)],
                ))
            }
            Backend::Rust => {
                manifest.push_str("[editor_plugins]\nfixture = { path = \"editor\" }\n");
                let plugin = project.path().join("editor");
                std::fs::create_dir_all(plugin.join("src")).unwrap();
                let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
                std::fs::write(plugin.join("Cargo.toml"), format!(
                    "[package]\nname = \"rust-preview-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia-script-rs = {{ path = {:?} }}\nacacia-editor-rs = {{ path = {:?} }}\n",
                    crates.join("acacia-script-rs"), crates.join("acacia-editor-rs"),
                )).unwrap();
                acacia_project::cargo_workspace::write_default(project.path(), &["editor"])
                    .unwrap();
                std::fs::write(
                    plugin.join("src/lib.rs"),
                    include_str!("provider_fixture.rs").replace("__LOG_PATH__", &log_path),
                )
                .unwrap();
                None
            }
        };
        std::fs::write(project.path().join("acacia.toml"), manifest).unwrap();
        if assembly.is_none() {
            acacia_editor::project::run_build_scripts_blocking(
                &BuildScriptsParams {
                    project_dir: project.path().to_owned(),
                },
                &BuildCancelHandle::new(),
            )
            .unwrap();
        }

        let mut state = EditorState::default();
        state.set_project("previews", project.path().display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        state.set_assets(vec![
            // Every data asset has one extension, which the provider also
            // names, so only its data type tells these two apart.
            data_asset("swatch", "PaletteSwatch"),
            data_asset("other", "OtherData"),
            data_asset("first", "PaletteSwatch"),
            data_asset("second", "PaletteSwatch"),
            data_asset("broken", "PaletteSwatch"),
            AssetEntry::new("wave", "wave", "acacia.audio", "assets/wave.wavefixture"),
            AssetEntry::new("plain", "plain", "acacia.audio", "assets/plain.other"),
        ]);
        let services =
            crate::editor_services::fixture::services_for_session(EditorSession::from_state(state));
        services.dock().borrow_mut().select_panel(ASSET_PREVIEW);
        let fixture = Self {
            services,
            assembly,
            log,
            _build: build,
            _project: project,
            _lock: lock,
        };
        fixture.reload();
        fixture
    }

    fn reload(&self) {
        self.services
            .reload_extensions(self.assembly.as_deref())
            .unwrap()
            .expect("no build is running, so the reload is not put off");
    }

    /// What the provider's code was asked since the last time, and forget it.
    fn take(&self) -> Vec<String> {
        let lines = std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        std::fs::write(&self.log, "").unwrap();
        lines
    }

    /// Select an asset the provider previews, and return the preview's request.
    fn open(&self, selected: &str, data_type: &str) -> u64 {
        assert!(self.sync(selected));
        let calls = self.take();
        let [.., opened] = calls.as_slice() else {
            panic!("Nothing was opened for {selected}");
        };
        let (request, rest) = opened
            .strip_prefix("open:")
            .and_then(|opened| opened.split_once(':'))
            .unwrap_or_else(|| panic!("Expected an open, got {calls:?}"));
        assert_eq!(rest, format!("{selected}:{data_type}"));
        request.parse().unwrap()
    }

    fn snapshot(&self, selected: &str) -> EditorPanelSnapshot {
        let mut session = self.services.session().borrow_mut();
        assert!(session.select_asset(selected).is_success());
        session.snapshot()
    }

    fn sync(&self, selected: &str) -> bool {
        let snapshot = self.snapshot(selected);
        self.services.sync_asset_preview(&snapshot)
    }

    fn outcome(&self) -> Option<AssetPreviewOutcome> {
        let session = self.services.session().borrow();
        let status = session.presentation().asset_preview.clone();
        status.map(|status| status.outcome)
    }

    fn panel_detail(&self) -> String {
        let snapshot = self.services.session().borrow().snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        asset_preview_context(&snapshot, &structure).1
    }
}

impl Drop for ProviderFixture {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

fn data_asset(id: &str, data_type: &str) -> AssetEntry {
    AssetEntry::new(id, id, "acacia.data", format!("assets/{id}.acaciadata"))
        .with_data_type_name(data_type)
}

/// A preview that finishes after the asset changed must not replace the current
/// preview: the editor releases it again and keeps waiting for the current one.
/// The provider's queue is empty here, and this leaves it empty.
fn late_completion_cannot_replace_the_current_preview(fixture: &ProviderFixture) {
    let first = fixture.open("first", "PaletteSwatch");
    assert!(fixture.sync("second"));
    let second = first + 1;
    assert_eq!(
        fixture.take(),
        [
            format!("release:{first}"),
            format!("open:{second}:second:PaletteSwatch")
        ]
    );

    assert!(!fixture.sync("second"));
    assert_eq!(
        fixture.take(),
        [format!("poll:{second}"), format!("release:{first}")]
    );
    assert_eq!(fixture.outcome(), Some(AssetPreviewOutcome::Pending));
    assert!(!fixture.panel_detail().contains("preview of first"));

    assert!(fixture.sync("second"));
    assert_eq!(fixture.take(), [format!("poll:{second}")]);
    assert_eq!(fixture.panel_detail(), "preview of second");
    assert!(!fixture.sync("second"));
    assert_eq!(fixture.take(), Vec::<String>::new());
}

/// A provider's failure shows in the panel as its message, and the next asset
/// still works. The provider's queue ends empty.
fn a_failure_appears_in_the_panel(fixture: &ProviderFixture) {
    fixture.open("broken", "PaletteSwatch");
    let detail = fixture.panel_detail();
    assert!(
        detail.contains("Swatch Preview") && detail.contains("no decoder"),
        "{detail}"
    );
    assert!(!detail.contains(" at "), "A stack trace showed: {detail}");
    assert!(
        !fixture.sync("broken"),
        "A failed preview is not asked about again"
    );
    assert_eq!(fixture.take(), Vec::<String>::new());

    let next = fixture.open("wave", "none");
    assert!(fixture.sync("wave"));
    assert_eq!(fixture.take(), [format!("poll:{next}")]);
    assert_eq!(fixture.panel_detail(), "preview of wave");
    fixture.sync("plain");
    fixture.take();
}

fn only_declared_data_types_are_offered(fixture: &ProviderFixture) {
    let declared = fixture.services.managed_editor.borrow();
    assert_eq!(declared.asset_preview_providers.len(), 1);
    assert_eq!(
        declared.asset_preview_providers[0].data_types,
        ["PaletteSwatch"]
    );
    drop(declared);

    let swatch = fixture.open("swatch", "PaletteSwatch");
    assert!(fixture.sync("other"), "The other type shows no preview");
    assert_eq!(fixture.take(), [format!("release:{swatch}")]);
    assert_eq!(fixture.outcome(), None);

    assert_eq!(fixture.open("wave", "none"), swatch + 1);
    assert!(fixture.sync("plain"));
    assert_eq!(fixture.take(), [format!("release:{}", swatch + 1)]);
    assert_eq!(fixture.outcome(), None);
}

fn an_asset_switch_releases_the_preview(fixture: &ProviderFixture) {
    let first = fixture.open("first", "PaletteSwatch");
    assert!(fixture.sync("second"));
    assert_eq!(
        fixture.take(),
        [
            format!("release:{first}"),
            format!("open:{}:second:PaletteSwatch", first + 1)
        ]
    );
}

fn a_project_close_releases_the_preview(fixture: &ProviderFixture) {
    let held = fixture.open("swatch", "PaletteSwatch");
    let mut closed = fixture.snapshot("swatch");
    closed.project_path.clear();
    closed.assets.clear();
    assert!(fixture.services.sync_asset_preview(&closed));
    assert_eq!(fixture.take(), [format!("release:{held}")]);
    assert_eq!(fixture.outcome(), None);
}

/// The release reaches the code that opened the preview, before it unloads, and
/// the reloaded code opens the preview again under a new request.
fn a_reload_releases_the_preview(fixture: &ProviderFixture) {
    let held = fixture.open("swatch", "PaletteSwatch");
    fixture.reload();
    assert_eq!(
        fixture.take(),
        [format!("release:{held}"), "unloading".to_owned()]
    );
    assert_eq!(fixture.open("swatch", "PaletteSwatch"), held + 1);
}

fn a_shutdown_releases_the_preview(fixture: &ProviderFixture) {
    fixture.sync("first");
    let calls = fixture.take();
    let opened = calls.last().unwrap();
    let held: u64 = opened.split(':').nth(1).unwrap().parse().unwrap();
    fixture.services.shutdown_with_host();
    assert_eq!(
        fixture.take(),
        [format!("release:{held}"), "unloading".to_owned()]
    );
}

/// The provider's id reaches the backend that declared it, and an unknown id
/// reaches nothing.
fn the_provider_routes_to_its_backend(fixture: &ProviderFixture, backend: Backend) {
    let invocations = fixture.services.extension_invocations.borrow();
    assert_eq!(
        invocations.asset_preview_provider("fixture.preview"),
        Ok(match backend {
            Backend::CoreClr => ExtensionProvider::CoreClr,
            Backend::Rust => ExtensionProvider::Rust,
        })
    );
    assert!(invocations.asset_preview_provider("unknown").is_err());
}

fn the_provider_follows_the_editor(backend: Backend) {
    let fixture = ProviderFixture::new(backend);
    the_provider_routes_to_its_backend(&fixture, backend);
    late_completion_cannot_replace_the_current_preview(&fixture);
    a_failure_appears_in_the_panel(&fixture);
    only_declared_data_types_are_offered(&fixture);
    an_asset_switch_releases_the_preview(&fixture);
    a_project_close_releases_the_preview(&fixture);
    a_reload_releases_the_preview(&fixture);
    a_shutdown_releases_the_preview(&fixture);
}

#[test]
fn a_managed_provider_follows_the_editor() {
    the_provider_follows_the_editor(Backend::CoreClr);
}

#[test]
fn a_rust_provider_follows_the_editor() {
    the_provider_follows_the_editor(Backend::Rust);
}
