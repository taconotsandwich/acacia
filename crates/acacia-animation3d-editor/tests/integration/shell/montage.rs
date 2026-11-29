use super::*;
use acacia_animation3d_editor::montage_authoring::{
    BlendCurve, Montage, MontageEditorSnapshot, PlaybackStop, SlotReplacement,
};
use acacia_core::Asset;
use acacia_editor::session::EditorSession;
use acacia_ui_api::UiElementId;
use acacia_ui_script::UiPresentationCommands;

use super::skeletal_clip::rig;

const SECTIONS: &str = "montage-sections";
const EVENTS: &str = "montage-events";

/// The editor showing the Animation panel, over a project holding one imported
/// rig and its one-second clip. Everything here goes through the pointer and the
/// keyboard; only the panel's scroll offset is set directly.
struct Panel {
    temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
}

impl Panel {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let thread = SessionThread::spawn(move || {
            EditorSession::create_project(&root, None).unwrap();
            let path = root.join("acacia.toml");
            let mut manifest = std::fs::read_to_string(&path)
                .unwrap()
                .parse::<toml_edit::DocumentMut>()
                .unwrap();
            for package in ["acacia-animation3d", "acacia-import-gltf"] {
                manifest["engine"]["packages"]["enabled"]
                    .as_array_mut()
                    .unwrap()
                    .push(package);
            }
            std::fs::write(path, manifest.to_string()).unwrap();
            let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
            rig::write_rig(&root.join("assets"), "rig", 1.0);
            let registered = session.register_asset("assets/rig.gltf");
            assert!(registered.is_success(), "{registered:?}");
            let imported = session.import_asset("assets/rig.gltf");
            assert!(imported.is_success(), "{imported:?}");
            session
        })
        .unwrap();
        let (mut app, thread, entity) = fixture_from(thread);
        asset_preview::show(&mut app, "assets", "animation");
        run_until_idle(&mut app);
        Self {
            temp,
            app,
            thread,
            entity,
        }
    }

    fn view(&self) -> MontageEditorSnapshot {
        self.thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<MontageEditorSnapshot>()
            .cloned()
            .unwrap()
    }

    fn source(&self) -> std::path::PathBuf {
        self.temp
            .path()
            .join("project")
            .join(self.view().source_path)
    }

    fn element(&self, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .element_handle(id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    fn row(&self, collection: &str, key: &str, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .collection_item_handle(
                document.element_handle(collection).unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(key.into()),
                id,
            )
            .unwrap_or_else(|| panic!("no element {id} in row {key} of {collection}"))
    }

    fn text_of(&self, element: UiElementId) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        acacia_ui_mount::presentation_text(store.get(self.entity).unwrap(), element).unwrap()
    }

    fn text(&self, id: &str) -> String {
        self.text_of(self.element(id))
    }

    fn row_text(&self, collection: &str, key: &str, id: &str) -> String {
        self.text_of(self.row(collection, key, id))
    }

    /// The panel scrolled to show `element`, and where the middle of it is then.
    fn reveal(&mut self, element: UiElementId) -> [f32; 2] {
        let panel = self.element("montage-panel");
        self.scroll(panel, 0.0);
        let offset = self.rect(element).y - self.rect(panel).y - 8.0;
        self.scroll(panel, offset.max(0.0));
        let rect = self.rect(element);
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    fn scroll(&mut self, panel: UiElementId, offset: f32) {
        self.app
            .world
            .resource_mut::<UiPresentationCommands>()
            .set_scroll_offset(panel, [0.0, offset]);
        run_until_idle(&mut self.app);
    }

    fn rect(&self, element: UiElementId) -> acacia_ui_api::UiElementRect {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&self.app.world, document, element).unwrap()
    }

    fn click(&mut self, element: UiElementId) {
        let point = self.reveal(element);
        click_at(&mut self.app, point);
    }

    fn press(&mut self, id: &str) {
        self.click(self.element(id));
    }

    fn press_row(&mut self, collection: &str, key: &str, id: &str) {
        self.click(self.row(collection, key, id));
    }

    /// Clicks into the field, replaces what it holds and presses Enter.
    fn fill_element(&mut self, element: UiElementId, value: &str) {
        self.click(element);
        viewport::keys(&mut self.app, &[("End", true), ("End", false)]);
        viewport::keys(
            &mut self.app,
            &[
                ("ShiftLeft", true),
                ("Home", true),
                ("Home", false),
                ("ShiftLeft", false),
            ],
        );
        let frames = self
            .app
            .world
            .resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
                value.into(),
            )),
        });
        self.app.update();
        self.app
            .world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(&mut self.app);
        viewport::keys(&mut self.app, &[("Enter", true), ("Enter", false)]);
        run_until_idle(&mut self.app);
    }

    fn fill(&mut self, id: &str, value: &str) {
        self.fill_element(self.element(id), value);
    }

    fn fill_row(&mut self, collection: &str, key: &str, id: &str, value: &str) {
        self.fill_element(self.row(collection, key, id), value);
    }

    fn create(&mut self, name: &str) {
        self.press("animation-new");
        self.fill("montage-create-name", name);
        self.press("montage-create");
        assert!(
            self.thread
                .handle()
                .read()
                .snapshot
                .extensions
                .get::<MontageEditorSnapshot>()
                .is_some()
        );
    }

    /// Section "A" plays the first half of the clip and leads to "B", the rest.
    fn split(&mut self) {
        self.fill_row(SECTIONS, "0", "montage-section-name", "A");
        self.fill_row(SECTIONS, "0", "montage-section-end", "0.5");
        self.press("montage-add-section");
        self.fill_row(SECTIONS, "1", "montage-section-name", "B");
        self.fill_row(SECTIONS, "1", "montage-section-start", "0.5");
        self.fill_row(SECTIONS, "1", "montage-section-end", "1");
        self.press_row(SECTIONS, "0", "montage-section-next");
        self.press_row(SECTIONS, "0", "montage-section-next");
        assert_eq!(
            self.row_text(SECTIONS, "0", "montage-section-next"),
            "Then: B"
        );
    }
}

#[test]
fn every_montage_setting_is_authored_in_the_panel_and_saved_only_by_apply() {
    let mut panel = Panel::new();
    panel.create("Attack");
    let source = panel.source();
    assert!(panel.text("montage-name").ends_with("Attack.acaciadata"));
    assert_eq!(
        panel.row_text(SECTIONS, "0", "montage-section-name"),
        "Main"
    );
    let saved = std::fs::read(&source).unwrap();

    // A field only visited edits nothing.
    panel.press("montage-slot");
    panel.press("montage-blend-in");
    panel.press("montage-trigger");
    assert!(!panel.view().dirty);
    assert!(!panel.view().can_undo);

    panel.fill("montage-slot", "upper");
    panel.press("montage-root-motion");
    panel.fill("montage-blend-in", "0.5");
    panel.press("montage-blend-in-curve");
    panel.fill("montage-blend-out", "0.25");
    panel.press("montage-blend-out-curve");
    panel.press("montage-blend-out-curve");
    panel.fill("montage-trigger", "0.125");
    panel.press("montage-replacement");
    panel.press("montage-owner-exit");

    assert_eq!(panel.text("montage-slot"), "upper");
    assert_eq!(panel.text("montage-root-motion"), "Root motion: on");
    assert_eq!(panel.text("montage-blend-in"), "0.5");
    assert_eq!(panel.text("montage-blend-in-curve"), "Ease in");
    assert_eq!(panel.text("montage-blend-out-curve"), "Ease out");
    assert_eq!(panel.text("montage-trigger"), "0.125");
    assert_eq!(
        panel.text("montage-replacement"),
        "When the slot is held: cut it"
    );
    assert_eq!(
        panel.text("montage-owner-exit"),
        "When the owner ends: stop at once"
    );
    let descriptor = panel.view().descriptor;
    assert_eq!(descriptor.slot, "upper");
    assert!(descriptor.root_motion);
    assert_eq!(descriptor.blend_in.duration, 0.5);
    assert_eq!(descriptor.blend_in.curve, BlendCurve::EaseIn);
    assert_eq!(descriptor.blend_out.duration, 0.25);
    assert_eq!(descriptor.blend_out.curve, BlendCurve::EaseOut);
    assert_eq!(descriptor.blend_out_trigger, 0.125);
    assert_eq!(descriptor.interruption.replacement, SlotReplacement::Cut);
    assert_eq!(
        descriptor.interruption.on_owner_exit,
        PlaybackStop::Immediate
    );

    panel.split();
    panel.fill_row(SECTIONS, "1", "montage-section-rate", "2");
    let sections = panel.view().descriptor.sections;
    assert_eq!(
        (sections[0].name.as_str(), sections[0].clip_end),
        ("A", 0.5)
    );
    assert_eq!(sections[0].next_section.as_deref(), Some("B"));
    assert_eq!(
        (sections[1].name.as_str(), sections[1].clip_start),
        ("B", 0.5)
    );
    assert_eq!((sections[1].clip_end, sections[1].speed), (1.0, 2.0));
    assert_eq!(sections[1].clip.clip_id, sections[0].clip.clip_id);

    // The first section is where playback enters, so moving one changes the entry.
    panel.press_row(SECTIONS, "1", "montage-section-up");
    assert_eq!(panel.row_text(SECTIONS, "0", "montage-section-name"), "B");
    panel.press_row(SECTIONS, "0", "montage-section-down");
    assert_eq!(panel.row_text(SECTIONS, "0", "montage-section-name"), "A");

    panel.press_row(SECTIONS, "0", "montage-section-add-event");
    panel.press_row(SECTIONS, "1", "montage-section-add-marker");
    panel.fill_row(EVENTS, "0:0", "montage-event-name", "Hit");
    panel.fill_row(EVENTS, "0:0", "montage-event-start", "0.125");
    panel.fill_row(EVENTS, "0:0", "montage-event-end", "0.25");
    panel.fill_row(EVENTS, "1:0", "montage-event-name", "Step");
    let sections = panel.view().descriptor.sections;
    let hit = &sections[0].events[0];
    assert_eq!(
        (hit.name.as_str(), hit.start, hit.end),
        ("Hit", 0.125, 0.25)
    );
    let step = &sections[1].events[0];
    assert_eq!(
        (step.name.as_str(), step.start, step.end),
        ("Step", 0.0, 0.0)
    );

    assert_eq!(std::fs::read(&source).unwrap(), saved);
    assert!(panel.view().dirty);
    assert_eq!(panel.view().validation, Ok(()));

    panel.press("montage-undo");
    assert_eq!(panel.view().descriptor.sections[1].events[0].name, "Event");
    // A field keeps what was typed into it until focus leaves.
    panel.press("montage-slot");
    assert_eq!(panel.row_text(EVENTS, "1:0", "montage-event-name"), "Event");
    panel.press("montage-redo");
    assert_eq!(panel.row_text(EVENTS, "1:0", "montage-event-name"), "Step");

    let authored = panel.view().descriptor;
    panel.press("montage-apply");
    assert!(!panel.view().dirty);
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains(r#"slot = "upper""#), "{text}");
    assert!(text.contains(r#"name = "Hit""#), "{text}");
    assert!(text.contains(r#"next_section = "B""#), "{text}");

    // What was saved is what opens again.
    panel.press("montage-close");
    assert!(
        panel
            .thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<MontageEditorSnapshot>()
            .is_none()
    );
    panel.press("montage-load");
    assert_eq!(panel.view().descriptor, authored);
    assert_eq!(panel.row_text(EVENTS, "0:0", "montage-event-name"), "Hit");
}

#[test]
fn removing_a_section_or_an_event_in_the_panel_takes_its_links_with_it() {
    let mut panel = Panel::new();
    panel.create("Attack");
    panel.split();
    panel.press_row(SECTIONS, "1", "montage-section-add-marker");
    panel.press_row(EVENTS, "1:0", "montage-event-remove");
    assert!(panel.view().descriptor.sections[1].events.is_empty());

    panel.press_row(SECTIONS, "1", "montage-section-remove");
    let sections = panel.view().descriptor.sections;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].next_section, None);
    assert_eq!(
        panel.row_text(SECTIONS, "0", "montage-section-next"),
        "Then: end"
    );
}

#[test]
fn the_preview_shows_the_runtime_section_queue_weight_and_outgoing_blends() {
    let mut panel = Panel::new();
    panel.create("Attack");
    panel.split();

    panel.fill("montage-time", "0.1");
    assert_eq!(
        panel.text("montage-preview-active"),
        "Current: A. Queued: B. Weight: 0.50, blending in."
    );
    assert_eq!(panel.text("montage-preview-outgoing"), "Outgoing: none");
    assert!(
        panel
            .text("montage-preview-status")
            .starts_with("0.100 / 1.200 s.")
    );
    assert_eq!(
        panel.text("preview-detail"),
        "0.100 / 1.200 s. Rest pose: blue. Montage: orange."
    );

    panel.fill("montage-time", "0.6");
    assert_eq!(
        panel.text("montage-preview-active"),
        "Current: B. Queued: none. Weight: 1.00, playing."
    );

    panel.press_row(SECTIONS, "0", "montage-preview-queue");
    assert_eq!(
        panel.text("montage-preview-active"),
        "Current: B. Queued: A. Weight: 1.00, playing."
    );

    panel.fill("montage-time", "0.1");
    panel.press_row(SECTIONS, "1", "montage-preview-jump");
    assert!(
        panel
            .text("montage-preview-active")
            .starts_with("Current: B."),
        "{}",
        panel.text("montage-preview-active")
    );

    panel.press("montage-preview-restart");
    panel.press("montage-slot");
    assert_eq!(panel.text("montage-time"), "0");
    assert!(
        panel
            .text("montage-preview-active")
            .starts_with("Current: A. Queued: B.")
    );

    panel.fill("montage-time", "0.5");
    panel.press("montage-preview-interrupt");
    panel.fill("montage-time", "0.6");
    assert_eq!(
        panel.text("montage-preview-outgoing"),
        "Outgoing: B at weight 0.50, blending out"
    );
    assert!(
        panel
            .text("montage-preview-active")
            .ends_with("blending in.")
    );

    // Scrubbing back to before the interruption takes it back.
    panel.fill("montage-time", "0.3");
    assert_eq!(panel.text("montage-preview-outgoing"), "Outgoing: none");
}

#[test]
fn the_panel_stops_the_preview_and_shows_what_the_authored_policy_refuses() {
    let mut panel = Panel::new();
    panel.create("Attack");

    panel.fill("montage-time", "0.5");
    panel.press("montage-preview-stop");
    assert_eq!(panel.text("montage-preview-active"), "Nothing is playing.");
    assert!(
        panel
            .text("montage-preview-outgoing")
            .starts_with("Outgoing: Main at weight"),
        "{}",
        panel.text("montage-preview-outgoing")
    );
    assert!(
        panel
            .text("montage-preview-status")
            .contains("Playback: Cancelled, contribution: Outgoing.")
    );

    panel.press("montage-preview-restart");
    panel.fill("montage-time", "0.5");
    panel.press("montage-preview-stop-now");
    assert_eq!(panel.text("montage-preview-outgoing"), "Outgoing: none");
    assert!(
        panel
            .text("montage-preview-status")
            .contains("Playback: Cancelled, contribution: None.")
    );

    // Blend out, then cut, then refuse.
    panel.press("montage-preview-restart");
    panel.press("montage-replacement");
    panel.press("montage-replacement");
    assert_eq!(
        panel.text("montage-replacement"),
        "When the slot is held: keep it, refuse this one"
    );
    panel.fill("montage-time", "0.5");
    panel.press("montage-preview-interrupt");
    assert!(
        panel
            .text("montage-preview-status")
            .ends_with("Refused interruptions: 1.")
    );
    assert_eq!(panel.text("montage-preview-outgoing"), "Outgoing: none");
}

#[test]
fn an_invalid_draft_is_reported_and_cannot_be_applied_until_undone() {
    let mut panel = Panel::new();
    panel.create("Attack");
    let source = panel.source();
    let saved = std::fs::read(&source).unwrap();

    panel.fill_row(SECTIONS, "0", "montage-section-end", "-1");
    assert!(panel.view().validation.is_err());
    assert_eq!(
        panel.text("montage-status"),
        panel.view().validation.unwrap_err()
    );

    panel.press("montage-apply");
    assert!(panel.view().dirty);
    assert_eq!(std::fs::read(&source).unwrap(), saved);

    panel.press("montage-undo");
    assert_eq!(panel.view().validation, Ok(()));
    assert_eq!(
        panel.text("montage-status"),
        "Valid montage. The first section is where playback enters."
    );
}

#[test]
fn only_an_authored_montage_offers_to_open() {
    let mut panel = Panel::new();
    panel.create("Attack");
    let id = panel.view().asset_id.to_string();
    panel.press("montage-close");
    assert!(
        panel
            .thread
            .handle()
            .read()
            .snapshot
            .assets
            .iter()
            .any(|asset| asset.id == id && asset.kind == Montage::TYPE_NAME)
    );

    let selected = panel
        .thread
        .handle()
        .command(move |session| session.select_asset(&id))
        .unwrap();
    assert!(selected.is_success(), "{selected:?}");
    run_until_idle(&mut panel.app);
    panel.press("montage-load");
    assert!(panel.text("montage-name").ends_with("Attack.acaciadata"));
}
