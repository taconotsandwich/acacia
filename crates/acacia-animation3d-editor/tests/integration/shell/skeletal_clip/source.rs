//! Who owns an imported clip's keys, through the Animation panel's buttons. The
//! policy is written down in `acacia_animation3d_editor::project::animation::imported`.

use super::*;

const IMPORTED: &str = "Imported from ";
const UNCHANGED: &str = "Editable copy of ";

impl SkeletalClipFixture {
    fn visible(&self, id: &str) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_visible(document, document.element_handle(id).unwrap())
            .unwrap()
    }

    fn selected_asset(&self) -> String {
        self.thread
            .handle()
            .read()
            .snapshot
            .selected_asset_id
            .clone()
    }

    fn file(&self, id: &str) -> std::path::PathBuf {
        let snapshot = self.thread.handle().read().snapshot;
        let asset = snapshot.assets.iter().find(|asset| asset.id == id).unwrap();
        self.root().join(&asset.path)
    }

    fn pick_clip(&mut self, clip: &str) {
        self.click("animation-clip-choice");
        self.click_item("field-options", &format!("value\n{clip}"), "field-option");
        run_until_idle(&mut self.app);
    }

    /// Press the last key of the joint's translation curve, which puts the
    /// playhead on it. It sits on the lanes' right edge, so only the left half of
    /// its 22 px target can be pressed.
    fn select_last_key(&mut self) {
        let snapshot = self.thread.handle().read().snapshot;
        let panel = snapshot.animation_panel.as_ref().unwrap();
        let lane = panel
            .lanes
            .iter()
            .find(|lane| lane.id == "bone-1-translations")
            .unwrap();
        let index = lane.keys.last().unwrap().index;
        let point = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let key = document
                .collection_item_handle(
                    document.element_handle("animation-keys").unwrap(),
                    &acacia_ui_mount::UiSelectionKey::Text(index.to_string()),
                    "animation-key",
                )
                .unwrap();
            let rect =
                acacia_ui_mount::presentation_element_rect(&self.app.world, document, key).unwrap();
            [rect.x + 5.0, rect.y + rect.height.get() / 2.0]
        };
        click_at(&mut self.app, point);
        let snapshot = self.thread.handle().read().snapshot;
        let selected = snapshot.animation_selection.selected.as_ref().unwrap();
        assert_eq!(selected.index, index);
    }

    fn type_value(&mut self, id: &str, value: &str) {
        let point = menus::point(&self.app, self.entity, id, None);
        click_at(&mut self.app, point);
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

    fn joint_at_half(&mut self) -> f32 {
        self.scrub(0.5);
        let preview = self.preview();
        assert!((preview.frame.time - 0.5).abs() < 0.01);
        joint_height(&preview)
    }
}

fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.02
}

#[test]
fn a_copy_keeps_its_keys_through_a_reimport_until_it_is_refreshed() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    let imported = fixture.asset(CLIP, "hero");
    fixture.open_clip(&imported);

    // An imported clip only reads, and says who owns it.
    let status = fixture.text("animation-status");
    assert!(status.starts_with(IMPORTED), "{status}");
    assert!(status.contains("hero.gltf"), "{status}");
    assert!(fixture.visible("animation-source-copy"));
    assert!(!fixture.visible("animation-source-refresh"));
    assert!(!fixture.visible("animation-key-actions"));
    assert!(close(fixture.joint_at_half(), 1.5));

    // The copy opens in its place and plays what the source plays.
    fixture.click("animation-source-copy");
    let copy = fixture.selected_asset();
    assert_ne!(copy, imported);
    let file = fixture.file(&copy);
    let name = file.file_name().unwrap().to_str().unwrap();
    assert!(name.ends_with("_edit.acaciadata"), "{file:?}");
    assert!(
        file.parent().unwrap().ends_with("assets/animations"),
        "{file:?}"
    );
    let status = fixture.text("animation-status");
    assert!(status.starts_with(UNCHANGED), "{status}");
    assert!(!fixture.visible("animation-source-copy"));
    assert!(!fixture.visible("animation-source-refresh"));
    assert!(close(fixture.joint_at_half(), 1.5));

    // Its keys are the animator's now.
    fixture.click_structure_row("bone:1");
    fixture.select_last_key();
    assert!(fixture.visible("animation-key-actions"));
    fixture.type_value("animation-key-value-input", "[0, 5, 0]");
    assert!(close(fixture.joint_at_half(), 3.0));
    let authored = std::fs::read(&file).unwrap();

    // The transport plays the edit.
    fixture.click_while_playing("animation-play");
    for _ in 0..4 {
        host_frame(&mut fixture.app);
    }
    assert!(fixture.preview().playing);
    fixture.click_while_playing("animation-play");
    run_until_idle(&mut fixture.app);
    assert!(!fixture.preview().playing);
    fixture.click("animation-stop");
    assert_eq!(fixture.preview().frame.time, 0.0);
    assert_eq!(std::fs::read(&file).unwrap(), authored);

    // A reimport changes what was imported, and writes nothing to the copy.
    fixture.pick_clip(&imported);
    assert_eq!(fixture.selected_asset(), imported);
    rig::write_rig(&fixture.root().join("assets"), "hero", 3.0);
    fixture.reimport_from_inspector();
    assert!(close(fixture.joint_at_half(), 3.5));
    assert_eq!(std::fs::read(&file).unwrap(), authored);

    // The copy still plays the animator's keys, and says the source moved on.
    fixture.pick_clip(&copy);
    assert_eq!(fixture.selected_asset(), copy);
    let status = fixture.text("animation-status");
    assert!(status.contains("changed since this copy"), "{status}");
    assert!(fixture.visible("animation-source-refresh"));
    assert!(close(fixture.joint_at_half(), 3.0));

    // Taking the new keys is asked for, and undoes.
    fixture.click("animation-source-refresh");
    assert_ne!(std::fs::read(&file).unwrap(), authored);
    let status = fixture.text("animation-status");
    assert!(status.starts_with(UNCHANGED), "{status}");
    assert!(close(fixture.joint_at_half(), 3.5));
    fixture
        .thread
        .handle()
        .command(|session| session.undo())
        .unwrap();
    run_until_idle(&mut fixture.app);
    assert_eq!(std::fs::read(&file).unwrap(), authored);
    assert!(close(fixture.joint_at_half(), 3.0));
    fixture.finish();
}
