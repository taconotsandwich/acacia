use super::*;
use acacia_editor::panels::{PanelAvailability, VIEWPORT};
use acacia_terrain::terrain2d::ShapeTangentMode;

impl PointEditor {
    fn edit(&mut self, id: &str, value: &str, finish: UiEventKey) {
        let (canvas, source) = self.control(id);
        type_field(&mut self.app, canvas, &source, value);
        if finish.id == UiEventId::Focus {
            let stream = self.app.world.resource_mut::<UiActionStream>();
            stream.begin_frame();
            assert!(stream.push(
                canvas,
                source,
                0,
                finish,
                UiActionModifiers::EMPTY,
                UiActionPayload::new(UiActionPayloadData::Focus(
                    acacia_ui_api::UiOptionElementId::none(),
                )),
            ));
            run_until_idle(&mut self.app);
        } else {
            finish_field(&mut self.app, canvas, source, finish);
        }
    }

    fn click(&mut self, id: &str) {
        let (canvas, source) = self.control(id);
        let store = self.app.world.resource::<UiDocumentStore>();
        let rect = acacia_ui_mount::presentation_element_rect(
            &self.app.world,
            store.get(canvas).unwrap(),
            source.element,
        )
        .unwrap();
        let at = [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ];
        drop(store);
        window_focus(&mut self.app, true);
        click_at(&mut self.app, at);
    }

    fn assert_controls_fit(&self) {
        let store = self.app.world.resource::<UiDocumentStore>();
        let (_, shell) = store
            .iter()
            .find(|(_, document)| document.element_handle("viewport-overlays").is_some())
            .unwrap();
        let view = shell.element_handle("viewport-overlays").unwrap();
        let content = shell
            .collection_item_handle(
                view,
                &acacia_ui_mount::UiSelectionKey::Text(OVERLAY.into()),
                "viewport-overlay-content",
            )
            .unwrap();
        let bounds =
            acacia_ui_mount::presentation_element_rect(&self.app.world, shell, content).unwrap();
        for id in [
            "point-x",
            "point-y",
            "point-height",
            "point-variant",
            "point-linear",
            "point-continuous",
            "point-broken",
            "point-corner",
        ] {
            let (_, document) = store
                .iter()
                .find(|(_, document)| document.element_handle(id).is_some())
                .unwrap();
            let rect = acacia_ui_mount::presentation_element_rect(
                &self.app.world,
                document,
                document.element_handle(id).unwrap(),
            )
            .unwrap();
            assert!(
                rect.width.get() > 0.0
                    && rect.height.get() > 0.0
                    && rect.x >= bounds.x
                    && rect.y >= bounds.y
                    && rect.x + rect.width.get() <= bounds.x + bounds.width.get() + 0.01
                    && rect.y + rect.height.get() <= bounds.y + bounds.height.get() + 0.01,
                "{id} must fit in the overlay: {rect:?} in {bounds:?}"
            );
        }
    }

    fn shown(&self) -> bool {
        self.thread
            .handle()
            .with_services(|services| {
                services
                    .viewport_overlays()
                    .iter()
                    .any(|overlay| overlay.id == OVERLAY && overlay.shown())
            })
            .unwrap()
    }

    fn key(&mut self, key: &'static str) {
        self.thread
            .handle()
            .with_services(move |services| {
                assert!(services.extension_tool_key(key, true, ToolModifiers::default()));
            })
            .unwrap();
        self.refresh();
    }

    fn viewport_open(&mut self, open: bool) {
        self.thread
            .handle()
            .with_services(move |services| {
                let availability = if open {
                    PanelAvailability::all()
                } else {
                    let core = acacia_engine_packages::resolve_engine_packages(Vec::<&str>::new())
                        .unwrap();
                    PanelAvailability::for_packages(&core)
                };
                let mut dock = services.dock().borrow_mut();
                dock.set_panel_availability(availability);
                if open {
                    assert!(dock.open_or_select_panel(VIEWPORT));
                }
            })
            .unwrap();
        self.refresh();
    }
}

#[test]
fn controls_edit_local_values_and_match_keyboard_interpolation() {
    let _turn = managed_session_turn();
    let mut editor = PointEditor::new();
    assert!(!editor.shown(), "zero selected points");
    editor.select_point(0);
    assert!(editor.shown());
    editor.assert_controls_fit();
    assert_eq!(editor.text("point-x"), "-0.75");
    assert_eq!(editor.text("point-y"), "-0.75");
    for (field, value) in [
        ("point-x", "0.125"),
        ("point-y", "-0.25"),
        ("point-variant", "-5"),
    ] {
        let before = editor.points();
        editor.clear_undo();
        editor.edit(field, value, UiEventId::Focus.at(UiEventPhase::End));
        let after = editor.points();
        assert_eq!(&after[1..], &before[1..]);
        assert_eq!(after[0].height, before[0].height);
        assert_eq!(after[0].corner, before[0].corner);
        assert_eq!(after[0].left_tangent, before[0].left_tangent);
        assert_eq!(after[0].right_tangent, before[0].right_tangent);
        match field {
            "point-x" => assert_eq!(after[0].position.x, 0.125),
            "point-y" => assert_eq!(after[0].position.y, -0.25),
            _ => assert_eq!(after[0].sprite_variant, -5),
        }
        editor.undo();
        assert_eq!(editor.points(), before);
        assert!(!editor.thread.handle().read().snapshot.can_undo);
        assert!(
            editor
                .thread
                .handle()
                .command(|session| session.redo())
                .unwrap()
                .is_success()
        );
        editor.refresh();
        assert_eq!(editor.points(), after);
        assert_eq!(editor.text(field), value);
    }
    for (id, key, mode) in [
        ("point-continuous", "Digit2", ShapeTangentMode::Continuous),
        ("point-broken", "Digit3", ShapeTangentMode::Broken),
        ("point-linear", "Digit1", ShapeTangentMode::Linear),
    ] {
        let before = editor.points();
        editor.clear_undo();
        editor.click(id);
        let after = editor.points();
        assert_eq!(after[0].mode, mode);
        assert_eq!(&after[1..], &before[1..]);
        if mode != ShapeTangentMode::Linear {
            assert!(after[0].left_tangent.length() > 0.0);
            assert!(after[0].right_tangent.length() > 0.0);
        }
        editor.undo();
        assert_eq!(editor.points(), before);
        assert!(!editor.thread.handle().read().snapshot.can_undo);
        editor.key(key);
        assert_eq!(
            editor.points(),
            after,
            "overlay and keyboard share the transition"
        );
    }
    editor.close();
}

#[test]
fn invalid_cancelled_and_unchanged_drafts_leave_no_undo_entry() {
    let _turn = managed_session_turn();
    let mut editor = PointEditor::new();
    editor.select_point(0);
    let before = editor.points();
    editor.clear_undo();
    for (field, value) in [
        ("point-x", "NaN"),
        ("point-y", "Infinity"),
        ("point-height", "-1"),
        ("point-height", ""),
        ("point-variant", "2147483648"),
        ("point-variant", "1.5"),
        ("point-height", "2.25"),
    ] {
        editor.edit(field, value, UiEventId::Submit.at(UiEventPhase::End));
        assert_eq!(editor.points(), before, "{field}: {value}");
        assert!(!editor.thread.handle().read().snapshot.can_undo);
    }
    editor.edit(
        "point-height",
        "9",
        UiEventId::Submit.at(UiEventPhase::Cancel),
    );
    assert_eq!(editor.points(), before);
    assert_eq!(editor.text("point-height"), "2.25");
    assert!(!editor.thread.handle().read().snapshot.can_undo);
    editor.close();
}

#[test]
fn switching_selection_discards_drafts_and_hides_multiple_or_inactive_selection() {
    let _turn = managed_session_turn();
    let mut editor = PointEditor::new();
    editor.select_point(0);
    let before = editor.points();
    editor.clear_undo();
    let (canvas, source) = editor.control("point-height");
    type_field(&mut editor.app, canvas, &source, "9");
    editor.select_point(1);
    assert_eq!(editor.text("point-height"), "1");
    submit_field(&mut editor.app, canvas, source);
    assert_eq!(editor.points(), before);
    assert!(!editor.thread.handle().read().snapshot.can_undo);
    editor.select_point_with_modifiers(
        2,
        ToolModifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert!(!editor.shown(), "multiple selected points");
    editor.select_point(0);
    assert!(editor.shown());
    let (canvas, source) = editor.control("point-height");
    type_field(&mut editor.app, canvas, &source, "8");
    assert!(
        editor
            .thread
            .handle()
            .command(|session| session.activate_tool("select"))
            .unwrap()
            .is_success()
    );
    editor.refresh();
    assert!(!editor.shown(), "inactive shape tool");
    submit_field(&mut editor.app, canvas, source);
    assert_eq!(editor.points(), before);
    editor.close();
}

#[test]
fn viewport_recreation_reload_and_node_deletion_retire_old_actions() {
    let _turn = managed_session_turn();
    let mut editor = PointEditor::new();
    editor.select_point(0);
    let before = editor.points();
    let (old_canvas, old_source) = editor.control("point-height");
    type_field(&mut editor.app, old_canvas, &old_source, "9");
    editor.viewport_open(false);
    assert!(!editor.shown());
    editor.viewport_open(true);
    assert_eq!(editor.text("point-height"), "2.25");
    let (new_canvas, new_source) = editor.control("point-height");
    assert_ne!(
        (old_canvas, old_source.element),
        (new_canvas, new_source.element)
    );
    submit_field(&mut editor.app, old_canvas, old_source);
    assert_eq!(editor.points(), before);

    let assembly = editor.assembly.clone();
    editor
        .thread
        .handle()
        .with_services(move |services| {
            services.reload_extensions(Some(&assembly)).unwrap();
            assert!(
                services
                    .session()
                    .borrow_mut()
                    .activate_tool("acacia.terrain2d.shape")
                    .is_success()
            );
            services.sync_active_tool();
        })
        .unwrap();
    editor.refresh();
    assert!(
        !editor.shown(),
        "code reload discards the old point selection"
    );
    editor.select_point(0);
    assert_eq!(editor.text("point-height"), "2.25");
    submit_field(&mut editor.app, new_canvas, new_source);
    assert_eq!(editor.points(), before);
    editor.clear_undo();
    editor.edit("point-height", "4", UiEventId::Submit.at(UiEventPhase::End));
    assert_eq!(editor.points()[0].height, 4.0);
    editor.undo();
    assert_eq!(editor.points(), before);
    assert!(
        !editor.thread.handle().read().snapshot.can_undo,
        "reload leaves one edit handler"
    );

    let (canvas, source) = editor.control("point-height");
    type_field(&mut editor.app, canvas, &source, "7");
    assert!(
        editor
            .thread
            .handle()
            .command(|session| session.delete_selected_node())
            .unwrap()
            .is_success()
    );
    editor.refresh();
    assert!(!editor.shown());
    submit_field(&mut editor.app, canvas, source);
    editor.undo();
    assert_eq!(editor.points(), before);
    assert!(
        !editor.shown(),
        "restoring a node does not restore stale point drafts"
    );
    editor.close();
}
