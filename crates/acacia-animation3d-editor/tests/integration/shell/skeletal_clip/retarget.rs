//! Authoring a retarget map through the panel an animator uses: the create row,
//! the skeleton, bone and clip pickers, the row settings and Apply.

use super::*;
use acacia_animation3d_editor::retarget_authoring::{
    RetargetEditorSnapshot, RetargetGoalSpace, RetargetMapDocument, RetargetTranslation,
    UnmappedBonePolicy,
};
use acacia_ui_api::UiElementId;

impl SkeletalClipFixture {
    /// Make the Animation panel the large one and create a map from it.
    fn create_map(&mut self, name: &str) {
        asset_preview::show(&mut self.app, "viewport", "animation");
        run_until_idle(&mut self.app);
        self.press_visible("animation-new");
        let field = self.named("retarget-create-name");
        let source = self.source(field);
        type_field(&mut self.app, self.entity, &source, name);
        self.press_visible("retarget-create");
    }

    /// Press a control outside the map's panel, which has nothing to scroll.
    fn press_visible(&mut self, id: &str) {
        let point = hierarchy::center(&self.app, self.entity, self.named(id));
        click_at(&mut self.app, point);
    }

    fn map(&self) -> RetargetEditorSnapshot {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned()
            .unwrap()
    }

    /// What Apply wrote.
    fn saved(&self) -> RetargetMapDocument {
        let bytes = std::fs::read(self.map().source_path).unwrap();
        RetargetMapDocument::parse(&bytes).unwrap()
    }

    fn named(&self, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        store.get(self.entity).unwrap().element_handle(id).unwrap()
    }

    fn item(&self, view: &str, key: &str, local: &str) -> Option<UiElementId> {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document.collection_item_handle(
            document.element_handle(view).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
    }

    fn cell(&self, view: &str, row: usize, local: &str) -> UiElementId {
        self.item(view, &row.to_string(), local).unwrap()
    }

    fn source(&self, element: UiElementId) -> acacia_ui_mount::UiActionSource {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::UiActionSource::new(document, document.resolve(element).unwrap())
    }

    fn scroll_panel(&mut self, offset: f32) {
        let panel = self.named("retarget-panel");
        self.app
            .world
            .resource_mut::<acacia_ui::script::UiPresentationCommands>()
            .set_scroll_offset(panel, [0.0, offset]);
        for _ in 0..8 {
            self.app.update();
        }
    }

    /// Scroll the panel until the control shows, and say where it is.
    fn reveal(&mut self, element: UiElementId) -> [f32; 2] {
        self.scroll_panel(0.0);
        let top = |fixture: &Self, element| {
            let store = fixture.app.world.resource::<UiDocumentStore>();
            let document = store.get(fixture.entity).unwrap();
            acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, element)
                .unwrap()
                .y
        };
        let offset = top(self, element) - top(self, self.named("retarget-panel"));
        self.scroll_panel(offset);
        hierarchy::center(&self.app, self.entity, element)
    }

    fn press_element(&mut self, element: UiElementId) {
        let point = self.reveal(element);
        click_at(&mut self.app, point);
    }

    fn press(&mut self, id: &str) {
        self.press_element(self.named(id));
    }

    fn press_cell(&mut self, view: &str, row: usize, local: &str) {
        self.press_element(self.cell(view, row, local));
    }

    /// Type into a field and press Enter.
    fn enter(&mut self, element: UiElementId, value: &str) {
        let source = self.source(element);
        type_field(&mut self.app, self.entity, &source, value);
        submit_field(&mut self.app, self.entity, source);
    }

    fn option(&self, value: &str) -> Option<UiElementId> {
        let key = format!("value\n{value}");
        self.item("field-options", &key, "field-option")
    }

    /// Choose a row of the open picker.
    fn choose(&mut self, value: &str) {
        self.click_item("field-options", &format!("value\n{value}"), "field-option");
        run_until_idle(&mut self.app);
    }

    fn choose_skeletons(&mut self, source: &str, target: &str) {
        let source = self.asset(SKELETON, source);
        let target = self.asset(SKELETON, target);
        self.press("retarget-source");
        self.choose(&source);
        self.press("retarget-target");
        self.choose(&target);
        let map = self.map();
        assert_eq!(map.descriptor.source_skeleton.to_string(), source);
        assert_eq!(map.descriptor.target_skeleton.to_string(), target);
    }

    /// The picker value of a bone, on the source side or the target's.
    fn bone(&self, source: bool, name: &str) -> String {
        let map = self.map();
        let pose = if source {
            map.source_skeleton
        } else {
            map.target_skeleton
        };
        let bones = pose.unwrap().bones;
        let bone = bones
            .iter()
            .find(|bone| bone.path.last().unwrap() == name)
            .unwrap();
        bone.index.to_string()
    }

    fn cell_text(&self, view: &str, row: usize, local: &str) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_text(document, self.cell(view, row, local)).unwrap()
    }

    fn diagnostic(&self, key: &str) -> Option<String> {
        let row = self.item("retarget-diagnostics", key, "retarget-diagnostic")?;
        let store = self.app.world.resource::<UiDocumentStore>();
        acacia_ui_mount::presentation_text(store.get(self.entity).unwrap(), row).ok()
    }

    /// Reimport a rig from the inspector, with the map still open.
    fn reimport_rig(&mut self, name: &str) {
        let skeleton = self.asset(SKELETON, name);
        self.thread
            .handle()
            .with_session(move |session| session.select_asset(&skeleton))
            .unwrap();
        run_until_idle(&mut self.app);
        self.reimport_from_inspector();
    }
}

#[test]
fn a_map_is_bound_through_its_skeleton_and_bone_pickers() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0), ("villain", 2.0), ("third", 3.0)]);
    fixture.create_map("Walk");
    let map = fixture.map();
    assert!(map.source_path.ends_with("Walk.acaciadata"), "{map:?}");

    // The skeletons come from a picker of the project's skeletons, which offers
    // no way to leave a map without one.
    fixture.choose_skeletons("villain", "third");
    assert!(fixture.text("retarget-target").contains("/third."));
    let third = fixture.asset(SKELETON, "third");
    fixture.press("retarget-target");
    fixture.choose("");
    viewport::keys(&mut fixture.app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut fixture.app);
    assert_eq!(fixture.map().descriptor.target_skeleton.to_string(), third);
    assert!(fixture.notification().is_some());
    fixture.dismiss_notifications();

    // A new row asks for its bones, and the map cannot apply without them.
    fixture.press("retarget-add");
    for local in ["retarget-bone-source", "retarget-bone-target"] {
        let label = fixture.cell_text("retarget-mappings", 0, local);
        assert_eq!(label, "Choose bone");
    }
    assert_eq!(
        fixture.diagnostic("Mapping 1 source").unwrap(),
        "Mapping 1 source: choose a bone."
    );
    assert!(fixture.map().validation.is_err());

    // A bone picker lists its side's bones and filters them by name.
    fixture.press_cell("retarget-mappings", 0, "retarget-bone-source");
    let (root, joint) = (fixture.bone(true, "root"), fixture.bone(true, "joint"));
    assert!(fixture.option(&root).is_some());
    assert!(fixture.option(&joint).is_some());
    let filter = fixture.source(fixture.named("picker-filter"));
    type_field(&mut fixture.app, fixture.entity, &filter, "joint");
    assert!(fixture.option(&root).is_none());
    fixture.choose(&joint);
    assert_eq!(
        fixture.map().descriptor.mappings[0].source.0,
        ["root", "joint"]
    );
    assert_eq!(
        fixture.cell_text("retarget-mappings", 0, "retarget-bone-source"),
        format!("{joint}: root/joint")
    );
    assert_eq!(fixture.diagnostic("Mapping 1 source"), None);

    fixture.press_cell("retarget-mappings", 0, "retarget-bone-target");
    let joint = fixture.bone(false, "joint");
    fixture.choose(&joint);
    assert_eq!(fixture.map().validation, Ok(()));

    // The row's settings, undoable while the draft lasts.
    for local in [
        "retarget-optional",
        "retarget-translation",
        "retarget-relative-scale",
        "retarget-root",
    ] {
        fixture.press_cell("retarget-mappings", 0, local);
    }
    let map = fixture.map();
    let mapping = &map.descriptor.mappings[0];
    assert!(mapping.optional && mapping.relative_scale);
    assert_eq!(mapping.translation, RetargetTranslation::ScaledDelta);
    assert_eq!(
        map.descriptor.root_motion.unwrap().source.0,
        mapping.source.0
    );
    fixture.press("retarget-undo");
    assert_eq!(fixture.map().descriptor.root_motion, None);
    fixture.press("retarget-redo");
    assert!(fixture.map().descriptor.root_motion.is_some());

    // The map's own settings, and the bones they leave unmapped.
    fixture.enter(fixture.named("retarget-scale"), "2.5");
    fixture.enter(fixture.named("retarget-alignment-y"), "90");
    // Committing a field again changes nothing, and nothing reports a failure.
    fixture.enter(fixture.named("retarget-alignment-y"), "90");
    assert_eq!(fixture.notification(), None);
    assert_eq!(fixture.text("retarget-unmapped"), "Unmapped: rest pose");
    assert_eq!(fixture.diagnostic("unmapped"), None);
    fixture.press("retarget-unmapped");
    assert_eq!(fixture.text("retarget-unmapped"), "Unmapped: reject");
    assert_eq!(
        fixture.diagnostic("unmapped").unwrap(),
        "Unmapped target bones (1): root"
    );
    fixture.press("retarget-match");
    assert_eq!(fixture.map().descriptor.mappings.len(), 2);
    assert_eq!(fixture.diagnostic("unmapped"), None);

    fixture.press("retarget-apply");
    let map = fixture.map();
    assert!(!map.dirty, "{map:?}");
    assert_eq!(map.descriptor.translation_scale, 2.5);
    assert_eq!(map.descriptor.unmapped_bones, UnmappedBonePolicy::Reject);
    assert_eq!(fixture.saved().descriptor(), &map.descriptor);
    fixture.finish();
}

#[test]
fn a_chain_row_binds_its_ends_and_a_goal_for_its_tip() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0), ("villain", 2.0)]);
    // A middle bone makes the chain long enough for a goal.
    fixture.edit_rig("villain", |gltf| {
        let nodes = gltf["nodes"].as_array_mut().unwrap();
        nodes.push(serde_json::json!({"name": "hip", "children": [2]}));
        gltf["nodes"][1]["children"] = serde_json::json!([3]);
        gltf["skins"][0]["joints"] = serde_json::json!([1, 3, 2]);
        let skin = gltf["skins"][0].as_object_mut().unwrap();
        skin.remove("inverseBindMatrices");
    });
    let villain = fixture.asset(SKELETON, "villain");
    let reimported = fixture
        .thread
        .handle()
        .with_session(move |session| session.reimport_asset(&villain))
        .unwrap();
    assert!(reimported.is_success(), "{reimported:?}");
    run_until_idle(&mut fixture.app);
    fixture.create_map("Arm");
    fixture.choose_skeletons("hero", "villain");

    fixture.press("retarget-add-chain");
    assert_eq!(
        fixture.diagnostic("Chain 1 target tip").unwrap(),
        "Chain 1 target tip: choose a bone."
    );
    assert!(fixture.map().validation.is_err());
    for (local, source, bone) in [
        ("retarget-chain-source-root", true, "root"),
        ("retarget-chain-source-tip", true, "joint"),
        ("retarget-chain-target-root", false, "root"),
        ("retarget-chain-target-tip", false, "joint"),
    ] {
        assert_eq!(
            fixture.cell_text("retarget-chains", 0, local),
            "Choose bone"
        );
        fixture.press_cell("retarget-chains", 0, local);
        let bone = fixture.bone(source, bone);
        fixture.choose(&bone);
    }
    let map = fixture.map();
    assert_eq!(map.validation, Ok(()));
    let chain = &map.descriptor.chains[0];
    assert_eq!(chain.source.tip.0, ["root", "joint"]);
    assert_eq!(chain.target.tip.0, ["root", "hip", "joint"]);

    // The bones the chain walks count as mapped.
    fixture.press("retarget-unmapped");
    assert_eq!(fixture.diagnostic("unmapped"), None);
    fixture.press("retarget-match");
    assert!(fixture.map().descriptor.mappings.is_empty());

    for local in [
        "retarget-chain-optional",
        "retarget-chain-translation",
        "retarget-chain-relative-scale",
    ] {
        fixture.press_cell("retarget-chains", 0, local);
    }
    let map = fixture.map();
    let chain = &map.descriptor.chains[0];
    assert!(chain.optional && chain.relative_scale);
    assert_eq!(chain.translation, RetargetTranslation::ScaledDelta);
    assert_eq!(chain.goal, None);

    // The goal cycles through its spaces, keeping the weight it was given.
    fixture.press_cell("retarget-chains", 0, "retarget-chain-goal");
    assert_eq!(
        fixture.cell_text("retarget-chains", 0, "retarget-chain-goal"),
        "Goal: model"
    );
    let weight = fixture.cell("retarget-chains", 0, "retarget-goal-weight");
    fixture.enter(weight, "0.25");
    fixture.press_cell("retarget-chains", 0, "retarget-chain-goal");
    let goal = fixture.map().descriptor.chains[0].goal.unwrap();
    assert_eq!(goal.space, RetargetGoalSpace::ChainRoot);
    assert_eq!(goal.weight, 0.25);
    assert_eq!(fixture.map().validation, Ok(()));
    fixture.press("retarget-apply");
    let map = fixture.map();
    assert!(!map.dirty, "{map:?}");
    assert_eq!(fixture.saved().descriptor(), &map.descriptor);

    // Past the last space it leaves the source again.
    fixture.press_cell("retarget-chains", 0, "retarget-chain-goal");
    fixture.press("retarget-apply");
    assert_eq!(fixture.saved().descriptor().chains[0].goal, None);

    fixture.press_cell("retarget-chains", 0, "retarget-chain-remove");
    assert!(fixture.map().descriptor.chains.is_empty());
    assert!(fixture.diagnostic("unmapped").unwrap().contains("root/hip"));
    fixture.finish();
}

#[test]
fn the_preview_samples_a_streamed_clip_through_the_draft() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0), ("villain", 2.0)]);
    let clip = authored::import_run(&mut fixture, "hero");
    fixture.create_map("Walk");
    fixture.choose_skeletons("hero", "villain");
    fixture.press("retarget-match");
    assert_eq!(fixture.text("retarget-clip"), "Choose source clip");

    fixture.press("retarget-clip");
    fixture.choose(&clip);
    assert_eq!(fixture.map().preview.unwrap().clip_id.to_string(), clip);
    assert_eq!(
        fixture.text("retarget-preview-status"),
        "0.000 / 1.000 s. Source: blue. Target: orange."
    );

    // A time in the second streamed segment, read from its compressed curves.
    fixture.enter(fixture.named("retarget-time"), "0.5");
    assert_eq!(
        fixture.text("retarget-preview-status"),
        "0.500 / 1.000 s. Source: blue. Target: orange."
    );
    let pose = fixture.map().preview.unwrap().pose.unwrap();
    let height = pose.source.model_matrices[1][13];
    assert!((height - 1.5).abs() < 0.02, "{height}");

    // The picker's empty row goes back to the rest poses.
    fixture.press("retarget-clip");
    fixture.choose("");
    assert_eq!(fixture.map().preview, None);
    assert_eq!(fixture.text("retarget-clip"), "Choose source clip");
    fixture.finish();
}

/// A reimport publishes all it rebuilds or nothing, so a required row stops the
/// rig that lost its bone. The panel says so until the row gives way, and only
/// then can the row bind what the rig holds now.
#[test]
fn a_required_row_stops_a_rig_reimport_until_it_gives_way_and_binds_the_new_bone() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0), ("villain", 2.0)]);
    fixture.create_map("Walk");
    fixture.choose_skeletons("hero", "villain");
    fixture.press("retarget-match");
    fixture.press("retarget-apply");
    assert!(!fixture.map().dirty);
    assert_eq!(fixture.diagnostic("import"), None);
    let row = fixture
        .map()
        .descriptor
        .mappings
        .iter()
        .position(|mapping| mapping.target.0 == ["root", "joint"])
        .unwrap();
    let bound = fixture.cell_text("retarget-mappings", row, "retarget-bone-target");
    assert!(bound.ends_with(": root/joint"), "{bound}");
    let name_joint = |name: &'static str| {
        move |gltf: &mut serde_json::Value| gltf["nodes"][2]["name"] = serde_json::json!(name)
    };

    fixture.edit_rig("villain", name_joint("arm"));
    fixture.reimport_rig("villain");

    let failure = fixture.diagnostic("import").unwrap();
    assert!(failure.contains("target bone path"), "{failure}");
    assert!(
        failure.contains("make the row optional or remove it"),
        "{failure}"
    );
    assert_eq!(
        fixture.cell_text("retarget-mappings", row, "retarget-bone-target"),
        bound
    );

    // Putting the rig back reimports it and the map with it, which settles that.
    fixture.edit_rig("villain", name_joint("joint"));
    fixture.reimport_rig("villain");
    assert_eq!(fixture.diagnostic("import"), None);

    fixture.edit_rig("villain", name_joint("arm"));
    fixture.reimport_rig("villain");
    assert!(fixture.diagnostic("import").is_some());

    // Apply imports the rig as what the map needs, so it stops there as well.
    fixture.enter(fixture.named("retarget-scale"), "2");
    fixture.press("retarget-apply");
    assert!(fixture.map().dirty);
    assert_eq!(fixture.saved().descriptor().translation_scale, 1.0);
    assert!(fixture.diagnostic("import").is_some());

    // An optional row lets it through, and now names the bone it lost.
    fixture.press_cell("retarget-mappings", row, "retarget-optional");
    fixture.press("retarget-apply");
    let map = fixture.map();
    assert!(!map.dirty, "{map:?}");
    assert_eq!(map.validation, Ok(()));
    assert_eq!(fixture.diagnostic("import"), None);
    assert_eq!(
        fixture.cell_text("retarget-mappings", row, "retarget-bone-target"),
        "Missing: root/joint"
    );
    assert_eq!(
        fixture
            .diagnostic(&format!("Mapping {} target", row + 1))
            .unwrap(),
        format!(
            "Mapping {} target: root/joint is missing; the row is skipped.",
            row + 1
        )
    );

    // Marked required again with nothing to bind, the row cannot apply.
    fixture.press_cell("retarget-mappings", row, "retarget-optional");
    assert!(fixture.map().validation.is_err());
    assert_eq!(
        fixture
            .diagnostic(&format!("Mapping {} target", row + 1))
            .unwrap(),
        format!(
            "Mapping {} target: root/joint is missing. Choose a bone.",
            row + 1
        )
    );

    // Bound to the bone's new name, it applies and has nothing left to say.
    fixture.press_cell("retarget-mappings", row, "retarget-bone-target");
    let arm = fixture.bone(false, "arm");
    fixture.choose(&arm);
    assert_eq!(fixture.map().validation, Ok(()));
    fixture.press("retarget-apply");
    let map = fixture.map();
    assert!(!map.dirty, "{map:?}");
    assert_eq!(
        fixture.diagnostic(&format!("Mapping {} target", row + 1)),
        None
    );

    // A bone added elsewhere reimports with the map and is there to bind.
    fixture.edit_rig("villain", |gltf| {
        let nodes = gltf["nodes"].as_array_mut().unwrap();
        nodes.push(serde_json::json!({"name": "tail"}));
        gltf["nodes"][1]["children"] = serde_json::json!([2, 3]);
        gltf["skins"][0]["joints"] = serde_json::json!([1, 2, 3]);
        let skin = gltf["skins"][0].as_object_mut().unwrap();
        skin.remove("inverseBindMatrices");
    });
    fixture.reimport_rig("villain");
    assert_eq!(fixture.diagnostic("import"), None);
    assert_eq!(fixture.map().validation, Ok(()));
    fixture.press("retarget-unmapped");
    let unmapped = fixture.diagnostic("unmapped").unwrap();
    assert!(unmapped.contains("root/tail"), "{unmapped}");
    fixture.finish();
}

/// The Inspector's name field is where an asset is renamed. A moved map used to
/// fail its next Apply with a duplicate asset ID for its own outputs.
#[test]
fn a_map_renamed_in_the_inspector_applies_at_its_new_path() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0), ("villain", 2.0)]);
    fixture.create_map("Walk");
    let before = fixture.map().source_path;

    let point = hierarchy::center(
        &fixture.app,
        fixture.entity,
        fixture.named("inspector-name"),
    );
    click_at(&mut fixture.app, point);
    viewport::keys(&mut fixture.app, &[("Home", true), ("Home", false)]);
    hierarchy_rows::type_text(&mut fixture.app, "Long");
    viewport::keys(&mut fixture.app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut fixture.app);

    let map = fixture.map();
    assert!(map.source_path.ends_with("LongWalk.acaciadata"), "{map:?}");
    assert!(!before.exists());
    assert_eq!(map.validation, Ok(()));
    assert!(fixture.text("retarget-status").starts_with("Valid map."));

    fixture.enter(fixture.named("retarget-scale"), "2");
    fixture.press("retarget-apply");

    let map = fixture.map();
    assert!(!map.dirty, "{map:?}");
    assert_eq!(fixture.saved().descriptor().translation_scale, 2.0);
    fixture.finish();
}
