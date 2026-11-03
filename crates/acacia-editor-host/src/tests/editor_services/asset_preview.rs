//! A provider preview in the running editor: a recording package editor stands
//! in for the provider, so these tests see what the host asks of its code.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, VecDeque},
    path::Path,
    rc::Rc,
};

use acacia_editor::panels::ASSET_PREVIEW;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_editor::presentation::preview::asset_preview_context;
use acacia_editor::presentation::preview::provider::AssetPreviewOutcome;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot, EditorState};
use acacia_editor_rs::LinkedEditors;
use serde_json::{Value, json};

use super::EditorServices;
use crate::managed_editor::{ExtensionProvider, LinkedDeclarations, LoadedEditorDeclarations};

const PLUGIN: &str = "recording_previews";
const PROVIDER: &str = "recording.wave";

/// How the provider answers the next open or poll; it answers pending when
/// nothing is scripted.
enum Answer {
    Ready(&'static str),
    Fail(&'static str),
    /// A ready answer naming another preview than the one asked about.
    ReadyFor(u64, &'static str),
}

#[derive(Default)]
struct RecordingPreviews {
    running: Cell<bool>,
    calls: RefCell<Vec<(String, Value)>>,
    answers: RefCell<VecDeque<Answer>>,
}

impl RecordingPreviews {
    /// The preview operations and lifecycle calls so far, and forget them.
    fn take(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.calls.borrow_mut())
    }

    fn take_names(&self) -> Vec<String> {
        self.take().into_iter().map(|(name, _)| name).collect()
    }
}

impl LinkedEditors for RecordingPreviews {
    fn plugins(&self) -> BTreeSet<&'static str> {
        BTreeSet::from([PLUGIN])
    }

    fn declarations(&self, _plugins: &BTreeSet<String>) -> Result<Value, String> {
        Ok(json!({
            "assetPreviewProviders": [{
                "id": PROVIDER,
                "displayName": "Wave Preview",
                "extensions": [".wavefixture"],
                "order": 0,
            }],
        }))
    }

    fn initialize(
        &self,
        _plugins: &BTreeSet<String>,
        _project: Option<&Path>,
        _state: &Value,
        _host: Box<dyn Fn(acacia_editor_rs::native::HostRequest) -> Result<Value, String>>,
    ) -> Result<Value, String> {
        self.running.set(true);
        Ok(json!([]))
    }

    fn is_running(&self) -> bool {
        self.running.get()
    }

    fn call(&self, operation: &str, arguments: &Value) -> Result<Value, String> {
        if !operation.starts_with("assetPreview") {
            return Ok(if operation == "windowCapture" {
                self.calls
                    .borrow_mut()
                    .push((operation.to_owned(), arguments.clone()));
                json!({ "failures": [] })
            } else {
                json!([])
            });
        }
        self.calls
            .borrow_mut()
            .push((operation.to_owned(), arguments.clone()));
        if operation == "assetPreviewRelease" {
            return Ok(Value::Null);
        }
        let request = &arguments["request"];
        match self.answers.borrow_mut().pop_front() {
            None => Ok(json!({ "request": request, "status": "pending" })),
            Some(Answer::Ready(detail)) => {
                Ok(json!({ "request": request, "status": "ready", "detail": detail }))
            }
            Some(Answer::Fail(error)) => Err(error.to_owned()),
            Some(Answer::ReadyFor(other, detail)) => {
                Ok(json!({ "request": other, "status": "ready", "detail": detail }))
            }
        }
    }

    fn package_asset(
        &self,
        _plugins: &BTreeSet<String>,
        uri: &str,
    ) -> Result<&'static [u8], String> {
        Err(format!("no asset {uri}"))
    }

    fn shutdown(&self) -> Value {
        self.running.set(false);
        self.calls
            .borrow_mut()
            .push(("shutdown".to_owned(), Value::Null));
        json!([])
    }
}

struct Fixture {
    project: tempfile::TempDir,
    previews: Rc<RecordingPreviews>,
    services: Rc<EditorServices>,
}

impl Fixture {
    /// A project holding two assets the provider previews and one it does
    /// not, with the Asset Preview panel showing.
    fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"previews\"\n[engine.packages]\nenabled = []\n",
        )
        .unwrap();
        let mut state = EditorState::default();
        state.set_project("previews", project.path().display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        state.set_assets(vec![
            AssetEntry::new("first", "first", "acacia.audio", "assets/first.wavefixture"),
            AssetEntry::new(
                "second",
                "second",
                "acacia.audio",
                "assets/second.wavefixture",
            ),
            AssetEntry::new("other", "other", "acacia.audio", "assets/other.other"),
        ]);
        let previews = Rc::new(RecordingPreviews::default());
        let services =
            crate::startup::tests::services_for_session(EditorSession::from_state(state));
        let services = Rc::new(
            Rc::try_unwrap(services)
                .ok()
                .unwrap()
                .with_linked_editors(Rc::clone(&previews) as Rc<dyn LinkedEditors>),
        );
        services.dock().borrow_mut().select_panel(ASSET_PREVIEW);
        assert!(services.dock().borrow().is_asset_preview_visible());
        let fixture = Self {
            project,
            previews,
            services,
        };
        fixture.install();
        fixture.previews.take();
        fixture
    }

    fn install(&self) {
        let linked = LinkedDeclarations::of(
            self.services.linked_editor.as_deref().unwrap(),
            BTreeSet::from([PLUGIN.to_owned()]),
        )
        .unwrap();
        let _host = self.services.extension_scope();
        let loaded = crate::managed_editor::load_project_startup_declarations(
            self.project.path(),
            None,
            None,
            None,
            &linked,
            &|| self.services.retire_rust_editor_for_reload(),
            &crate::managed_editor::NativeLibraries::new,
        )
        .unwrap();
        self.services.install_extensions(loaded).unwrap();
    }

    fn snapshot(&self, selected: &str) -> EditorPanelSnapshot {
        let mut session = self.services.session().borrow_mut();
        assert!(session.select_asset(selected).is_success());
        session.snapshot()
    }

    /// One tick's sync with `selected` selected, as the published snapshot
    /// with the session's status in it would show it to the panel.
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

impl Drop for Fixture {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

#[test]
fn the_host_opens_the_provider_of_the_selected_asset_and_tells_it_the_asset() {
    let fixture = Fixture::new();
    assert!(fixture.sync("first"));

    let calls = fixture.previews.take();
    assert_eq!(calls.len(), 1);
    let (operation, arguments) = &calls[0];
    assert_eq!(operation, "assetPreviewOpen");
    assert_eq!(arguments["provider"], PROVIDER);
    assert_eq!(
        arguments["project"],
        fixture.project.path().display().to_string()
    );
    assert_eq!(arguments["asset"]["id"], "first");
    assert_eq!(arguments["asset"]["path"], "assets/first.wavefixture");
    assert_eq!(arguments["asset"]["dataType"], Value::Null);
    assert!(arguments["request"].is_u64());
    assert_eq!(fixture.outcome(), Some(AssetPreviewOutcome::Pending));
    assert!(fixture.panel_detail().contains("Wave Preview"));

    // The panel has what it needs: a tick that changes nothing publishes nothing.
    assert!(!fixture.sync("first"));
    assert_eq!(fixture.previews.take_names(), ["assetPreviewPoll"]);

    fixture
        .previews
        .answers
        .borrow_mut()
        .push_back(Answer::Ready("2.5 s"));
    assert!(fixture.sync("first"));
    assert_eq!(fixture.panel_detail(), "2.5 s");
    assert_eq!(fixture.previews.take_names(), ["assetPreviewPoll"]);
    assert!(!fixture.sync("first"));
    assert!(fixture.previews.take().is_empty());
}

#[test]
fn an_asset_switch_releases_the_old_preview() {
    let fixture = Fixture::new();
    fixture.sync("first");
    let opened = fixture.previews.take().remove(0).1["request"].clone();

    fixture.sync("second");
    let calls = fixture.previews.take();
    assert_eq!(calls[0].0, "assetPreviewRelease");
    assert_eq!(calls[0].1["request"], opened);
    assert_eq!(calls[1].0, "assetPreviewOpen");
    assert_eq!(calls[1].1["asset"]["id"], "second");

    fixture.sync("other");
    assert_eq!(fixture.previews.take_names(), ["assetPreviewRelease"]);
    assert_eq!(fixture.outcome(), None);
}

#[test]
fn a_project_close_releases_the_preview() {
    let fixture = Fixture::new();
    fixture.sync("first");
    fixture.previews.take();

    let mut closed = fixture.snapshot("first");
    closed.project_path.clear();
    closed.assets.clear();
    assert!(fixture.services.sync_asset_preview(&closed));
    assert_eq!(fixture.previews.take_names(), ["assetPreviewRelease"]);
    assert_eq!(fixture.outcome(), None);
}

#[test]
fn hiding_the_panel_releases_the_preview() {
    let fixture = Fixture::new();
    fixture.sync("first");
    fixture.previews.take();

    fixture
        .services
        .dock()
        .borrow_mut()
        .toggle_panel(ASSET_PREVIEW);
    assert!(!fixture.services.dock().borrow().is_asset_preview_visible());
    fixture.sync("first");
    assert_eq!(fixture.previews.take_names(), ["assetPreviewRelease"]);
    assert_eq!(fixture.outcome(), None);
}

#[test]
fn an_extension_reload_releases_the_preview_before_its_code_stops() {
    let fixture = Fixture::new();
    fixture.sync("first");
    fixture.previews.take();

    fixture.install();
    let names = fixture.previews.take_names();
    let release = names.iter().position(|name| name == "assetPreviewRelease");
    let stop = names.iter().position(|name| name == "shutdown");
    assert!(release.unwrap() < stop.unwrap(), "{names:?}");
    assert_eq!(
        names
            .iter()
            .filter(|name| *name == "assetPreviewRelease")
            .count(),
        1,
        "{names:?}"
    );
    assert_eq!(fixture.outcome(), None);

    // The reloaded code takes the preview back.
    fixture.sync("first");
    assert_eq!(fixture.previews.take_names(), ["assetPreviewOpen"]);
}

#[test]
fn an_editor_shutdown_releases_the_preview_before_its_code_stops() {
    let fixture = Fixture::new();
    fixture.sync("first");
    fixture.previews.take();

    fixture.services.shutdown_with_host();
    assert_eq!(
        fixture.previews.take_names(),
        ["assetPreviewRelease", "windowCapture", "shutdown"]
    );
}

#[test]
fn a_late_answer_cannot_replace_the_current_preview() {
    let fixture = Fixture::new();
    fixture.sync("first");
    let old = fixture.previews.take().remove(0).1["request"]
        .as_u64()
        .unwrap();
    fixture.sync("second");
    fixture.previews.take();

    fixture
        .previews
        .answers
        .borrow_mut()
        .push_back(Answer::ReadyFor(old, "the first asset"));
    assert!(!fixture.sync("second"));
    assert_eq!(fixture.outcome(), Some(AssetPreviewOutcome::Pending));
    assert!(!fixture.panel_detail().contains("the first asset"));

    // What the late answer produced goes back to the provider.
    let calls = fixture.previews.take();
    assert_eq!(calls[0].0, "assetPreviewPoll");
    assert_eq!(calls[1].0, "assetPreviewRelease");
    assert_eq!(calls[1].1["request"], old);
}

#[test]
fn a_provider_failure_appears_in_the_panel_and_the_editor_goes_on() {
    let fixture = Fixture::new();
    fixture
        .previews
        .answers
        .borrow_mut()
        .push_back(Answer::Fail("no decoder"));
    assert!(fixture.sync("first"));
    let detail = fixture.panel_detail();
    assert!(detail.contains("no decoder"), "{detail}");
    assert!(detail.contains("Wave Preview"), "{detail}");

    // It is not asked again on every tick.
    fixture.previews.take();
    assert!(!fixture.sync("first"));
    assert!(fixture.previews.take().is_empty());

    fixture.sync("second");
    assert_eq!(
        fixture.previews.take_names(),
        ["assetPreviewRelease", "assetPreviewOpen"]
    );
    assert_eq!(fixture.outcome(), Some(AssetPreviewOutcome::Pending));
}

#[test]
fn an_answer_the_host_cannot_read_is_a_failure() {
    let reply = |answer: Result<Value, String>| {
        super::reply_of(
            acacia_editor::presentation::preview::provider::AssetPreviewToken(7),
            answer,
        )
        .outcome
    };
    assert!(matches!(
        reply(Ok(json!({ "status": "ready" }))),
        AssetPreviewOutcome::Failed(_)
    ));
    assert!(matches!(
        reply(Ok(json!({ "request": 7, "status": "sideways" }))),
        AssetPreviewOutcome::Failed(_)
    ));
    assert_eq!(
        reply(Ok(json!({ "request": 7, "status": "pending" }))),
        AssetPreviewOutcome::Pending
    );
}

#[test]
fn a_project_without_providers_never_reaches_extension_code() {
    let fixture = Fixture::new();
    let linked = LinkedDeclarations::default();
    let loaded = {
        let _host = fixture.services.extension_scope();
        crate::managed_editor::load_project_startup_declarations(
            fixture.project.path(),
            None,
            None,
            None,
            &linked,
            &|| fixture.services.retire_rust_editor_for_reload(),
            &crate::managed_editor::NativeLibraries::new,
        )
        .unwrap()
    };
    fixture.services.install_extensions(loaded).unwrap();
    fixture.previews.take();

    assert!(!fixture.sync("first"));
    assert!(fixture.previews.take().is_empty());
}

#[test]
fn a_managed_provider_shows_as_a_failure_in_the_panel() {
    let document = serde_json::from_value(json!({
        "assetPreviewProviders": [{ "id": PROVIDER, "displayName": "Wave Preview", "order": 0 }],
    }))
    .unwrap();
    let declarations =
        LoadedEditorDeclarations::from_provider(document, ExtensionProvider::CoreClr);
    assert_eq!(
        declarations.invocations.asset_preview_provider(PROVIDER),
        Ok(ExtensionProvider::CoreClr)
    );
    assert!(
        declarations
            .invocations
            .asset_preview_provider("unknown")
            .is_err()
    );

    let fixture = Fixture::new();
    let linked = fixture
        .services
        .extension_invocations
        .replace(declarations.invocations);
    assert!(fixture.sync("first"));
    let detail = fixture.panel_detail();
    assert!(detail.contains("no preview entry point"), "{detail}");
    assert!(fixture.previews.take().is_empty());
    fixture.services.extension_invocations.replace(linked);
}
