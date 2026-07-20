/// INVARIANT: blur commits must be identity-guarded. `changed has-focus` runs
/// deferred in the event loop, so by the time a parked field's blur callback
/// fires, the sinks have already swapped the bridge target and the reused row
/// delegates under it — every live property names the NEW target. The only
/// state from typing time is what the field captured synchronously in its
/// `edited` handler: `typed-stamp`. A blur commit whose live `commit-stamp`
/// no longer matches that capture is dropped (live-found on browser-quest:
/// with axe.power equal to bluesword.power, an in-flight axe edit landed in
/// bluesword — the equal value suppressed the `changed text` re-seed that
/// otherwise masks the race).
#[test]
fn blur_commits_are_identity_stamped() {
    let widgets_src = include_str!("../../../ui/widgets.slint");
    let inspector_src = super::inspector_ui_source();
    let assets_src = super::assets_ui_source();
    let hierarchy_src = super::hierarchy_ui_source();

    // Both text widgets capture the stamp at typing time and gate the blur
    // commit on it still matching.
    for (label, src) in [("FlatField", widgets_src), ("ChannelField", inspector_src)] {
        assert!(
            src.contains("root.typed-stamp = root.commit-stamp"),
            "{label} must capture commit-stamp synchronously in `edited`"
        );
        assert!(
            src.contains("root.typed-stamp == root.commit-stamp"),
            "{label} must gate its blur commit on the captured stamp"
        );
    }

    // Every inspector value row binds the shared row identity; the header
    // rename, assets selection strip, and hierarchy inline rename bind the
    // identity their commit handlers resolve at commit time.
    assert!(
        inspector_src.contains("property <string> row-stamp"),
        "FieldEditorRow must define the shared row identity stamp"
    );
    assert!(
        inspector_src
            .matches("commit-stamp: root.row-stamp;")
            .count()
            >= 15,
        "every FieldEditorRow text/channel/color widget must bind commit-stamp \
             (1 text + 13 channels + 1 color)"
    );
    assert!(
        inspector_src.contains("commit-stamp: EditorBridge.inspector-target-id"),
        "the inspector header rename field must stamp the inspector target"
    );
    assert_eq!(
        assets_src
            .matches("commit-stamp: EditorBridge.selected-asset-path;")
            .count(),
        2,
        "the assets selection strip name+labels fields must stamp the selected asset"
    );
    assert!(
        hierarchy_src.contains("commit-stamp: EditorBridge.inspector-target-id"),
        "the hierarchy inline-rename field must stamp the rename target"
    );
}

/// INVARIANT: hierarchy rows carry NO per-row active toggle. Enable/disable now
/// lives solely on the inspector header checkbox (the same undoable
/// `set-node-active` path), so this asserts the row drops the widget while the
/// inspector keeps the feature.
#[test]
fn hierarchy_rows_have_no_active_toggle() {
    let hierarchy_src = super::hierarchy_ui_source();
    let inspector_src = super::inspector_ui_source();

    // No per-row toggle: the row neither instantiates a MonoCheck nor wires the
    // node-active callback from a row delegate.
    assert!(
        !hierarchy_src.contains("MonoCheck"),
        "hierarchy rows must not host a per-row active-toggle MonoCheck"
    );
    assert!(
        !hierarchy_src.contains("set-node-active"),
        "the hierarchy row must not wire set-node-active; enable/disable lives \
             on the inspector header"
    );

    // Enable/disable is not lost: the inspector header checkbox still drives the
    // same undoable set-node-active path.
    assert!(
        inspector_src
            .contains("EditorActions.set-node-active(EditorBridge.inspector-target-id, value)"),
        "the inspector header checkbox must keep driving set-node-active so node \
             enable/disable survives removing the row toggle"
    );
}

#[test]
fn node_asset_inspector_actions_are_not_ui_package_owned() {
    let app_src = include_str!("../../app.rs");
    let floating_forwarders_src = include_str!("../floating_forwarders.rs");
    let inspector_actions_src = include_str!("../inspector_actions.rs");
    let node_asset_actions_src = include_str!("../inspector_node_asset_actions.rs");
    let ui_actions_src = include_str!("../inspector_ui_actions.rs");

    assert!(
        app_src.contains("mod inspector_node_asset_actions;")
            && !app_src.contains(
                "#[cfg(feature = \"editor-package-acacia-ui\")]\nmod inspector_node_asset_actions;"
            ),
        "Node asset inspector actions must be available without the UI package"
    );
    assert!(
        inspector_actions_src.contains("wire_node_asset_inspector_actions(window, actions);"),
        "main inspector wiring must register Node asset edit actions unconditionally"
    );
    assert!(
        node_asset_actions_src.contains("on_edit_node_asset_field")
            && node_asset_actions_src.contains("set_node_asset_node_field"),
        "Node asset edit callback must live in the Node asset inspector action module"
    );
    assert!(
        !ui_actions_src.contains("on_edit_node_asset_field")
            && !ui_actions_src.contains("set_node_asset_node_field"),
        "UI inspector actions must not own package-neutral Node asset editing"
    );
    assert!(
        floating_forwarders_src.contains("forward4!(\n        on_edit_node_asset_field")
            && !floating_forwarders_src.contains(
                "#[cfg(feature = \"editor-package-acacia-ui\")]\n    forward4!(\n        on_edit_node_asset_field"
            ),
        "floating Node asset edit forwarding must remain package-neutral"
    );
    for callback in [
        "on_select_ui_element",
        "on_edit_ui_element_field",
        "on_edit_css_stylesheet_field",
        "on_insert_ui_template",
        "on_prepare_ui_document_authoring",
        "on_toggle_ui_document_section",
        "on_create_ui_document",
    ] {
        let gated = format!("#[cfg(feature = \"editor-package-acacia-ui\")]\n    forward");
        let callback_index = floating_forwarders_src
            .find(callback)
            .unwrap_or_else(|| panic!("floating forwarders must mention `{callback}`"));
        let prefix_start = callback_index.saturating_sub(80);
        assert!(
            floating_forwarders_src[prefix_start..callback_index].contains(gated.as_str()),
            "floating forwarder `{callback}` must be UI-package gated"
        );
    }
}

#[test]
fn reference_picker_actions_are_split_from_inspector_mutations() {
    let app_src = include_str!("../../app.rs");
    let inspector_actions_src = include_str!("../inspector_actions.rs");
    let reference_actions_src = include_str!("../inspector_reference_actions.rs");

    assert!(
        app_src.contains("mod inspector_reference_actions;"),
        "reference picker actions must have a focused app module"
    );
    assert!(
        inspector_actions_src.contains("wire_reference_picker_actions(window, actions);"),
        "main inspector wiring must delegate reference picker callbacks"
    );
    for callback in [
        "on_reference_picker_opened",
        "on_reference_filter_changed",
        "on_reference_toggle_folder",
    ] {
        assert!(
            reference_actions_src.contains(callback),
            "reference picker module must own `{callback}`"
        );
        assert!(
            !inspector_actions_src.contains(callback),
            "generic inspector action module must not own `{callback}`"
        );
    }
}

#[test]
fn serialized_reference_type_picker_commits_exact_type_id_for_script_or_component() {
    let inspector = super::inspector_ui_source();
    assert!(inspector.contains("root.item.option-values[index]"));
    assert!(inspector.contains("EditorActions.edit-reference-type("));
    assert!(inspector.contains("root.item.script"));

    let fields = include_str!("../inspector_actions/fields.rs");
    assert!(fields.contains("bridge.on_edit_reference_type"));
    assert!(fields.contains(".set_node_script_reference_type("));
    assert!(fields.contains(".set_node_component_reference_type("));
    assert!(!fields.contains("EditorService"));
    assert!(fields.contains("(type_id != 0).then_some(type_id)"));
}

#[test]
fn layer_mask_actions_are_split_from_inspector_mutations() {
    let app_src = include_str!("../../app.rs");
    let inspector_actions_src = include_str!("../inspector_actions.rs");
    let layer_mask_actions_src = include_str!("../inspector_layer_mask_actions.rs");

    assert!(
        app_src.contains("mod inspector_layer_mask_actions;"),
        "layer-mask actions must have a focused app module"
    );
    assert!(
        inspector_actions_src.contains("wire_layer_mask_actions(window, actions);"),
        "main inspector wiring must delegate layer-mask callbacks"
    );
    for callback in ["on_layer_mask_bit_set", "on_edit_layer_mask_bit"] {
        assert!(
            layer_mask_actions_src.contains(callback),
            "layer-mask module must own `{callback}`"
        );
        assert!(
            !inspector_actions_src.contains(callback),
            "generic inspector action module must not own `{callback}`"
        );
    }
}

#[test]
fn component_inspector_actions_are_split_from_generic_inspector_wiring() {
    let app_src = include_str!("../../app.rs");
    let inspector_actions_src = include_str!("../inspector_actions.rs");
    let component_actions_src = include_str!("../inspector_component_actions.rs");

    assert!(
        app_src.contains("mod inspector_component_actions;"),
        "component inspector actions must have a focused app module"
    );
    assert!(
        inspector_actions_src.contains("wire_component_inspector_actions(window, actions);"),
        "main inspector wiring must delegate component mutation callbacks"
    );
    for callback in [
        "on_attach_component",
        "on_detach_script",
        "on_remove_component",
        "on_reset_component",
        "on_set_script_enabled",
    ] {
        assert!(
            component_actions_src.contains(callback),
            "component inspector action module must own `{callback}`"
        );
        assert!(
            !inspector_actions_src.contains(callback),
            "generic inspector action module must not own `{callback}`"
        );
    }
}

#[test]
fn inspector_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../inspector_actions.rs");
    let fields_src = include_str!("../inspector_actions/fields.rs");
    let view_src = include_str!("../inspector_actions/view.rs");
    let overrides_src = include_str!("../inspector_actions/overrides.rs");
    let reparent_src = include_str!("../inspector_actions/reparent.rs");

    for delegate in [
        "fields::wire_inspector_field_actions(window, actions);",
        "view::wire_inspector_view_actions(window, actions);",
        "overrides::wire_instance_override_actions(window, actions);",
        "reparent::wire_inspector_reparent_actions(window, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "inspector action coordinator must delegate `{delegate}`"
        );
    }
    assert!(
        !coordinator_src.contains("play_backend")
            && !coordinator_src.contains("playing: &Rc<RefCell<bool>>")
            && !coordinator_src.contains("Rc<RefCell<PlaySessionState>>")
            && !coordinator_src.contains("Rc<RefCell<RuntimePlayBackend>>"),
        "inspector wiring must receive the EditorSession, never raw play authorities"
    );

    for callback in [
        "on_rename_node",
        "on_edit_transform_field",
        "on_edit_component_field",
        "on_edit_array",
        "on_edit_script_field",
        "on_edit_asset_field",
        "on_edit_project_setting",
    ] {
        assert!(
            fields_src.contains(callback),
            "inspector field module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_set_inspector_locked",
        "on_set_inspector_debug",
        "on_component_filter_changed",
        "on_toggle_section_fold",
        "on_set_all_sections_folded",
    ] {
        assert!(
            view_src.contains(callback),
            "inspector view module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_revert_field", "on_revert_all"] {
        assert!(
            overrides_src.contains(callback),
            "inspector overrides module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_mark_reparent_source", "on_move_into_selected"] {
        assert!(
            reparent_src.contains(callback),
            "inspector reparent module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn build_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../build_actions.rs");
    let window_src = include_str!("../build_actions/window.rs");
    let platform_src = include_str!("../build_actions/platform.rs");
    let tasks_src = include_str!("../build_actions/tasks.rs");

    for delegate in [
        "window::wire_build_window_actions(window, actions);",
        "platform::wire_platform_build_actions(window, actions);",
        "tasks::wire_build_task_actions(window, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "build action coordinator must delegate `{delegate}`"
        );
    }

    for callback in ["on_open_build_window", "on_set_build_target"] {
        assert!(
            window_src.contains(callback),
            "build window module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "build action coordinator must not own `{callback}`"
        );
    }

    assert!(
        platform_src.contains("on_start_build"),
        "platform build module must own `on_start_build`"
    );
    assert!(
        !coordinator_src.contains("on_start_build"),
        "build action coordinator must not own `on_start_build`"
    );

    for callback in [
        "on_build_scripts",
        "on_cancel_job",
        "on_clear_finished_jobs",
    ] {
        assert!(
            tasks_src.contains(callback),
            "build task module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "build action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn dock_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../dock_actions.rs");
    let layout_src = include_str!("../dock_actions/layout.rs");
    let panels_src = include_str!("../dock_actions/panels.rs");
    let drag_src = include_str!("../dock_actions/drag.rs");

    for delegate in [
        "layout::wire_dock_layout_actions(window, actions);",
        "panels::wire_dock_panel_actions(window, actions);",
        "drag::wire_panel_drag_actions(window, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "dock action coordinator must delegate `{delegate}`"
        );
    }

    for callback in [
        "on_dock_area_resized",
        "on_dock_area_origin",
        "on_select_tab",
        "on_drag_splitter",
        "on_reset_layout",
        "on_save_layout",
    ] {
        assert!(
            layout_src.contains(callback),
            "dock layout module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "dock action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_toggle_panel", "on_drop_panel", "on_dock_floating_panel"] {
        assert!(
            panels_src.contains(callback),
            "dock panel module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "dock action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_panel_drag_started",
        "on_panel_drag_moved",
        "on_panel_drag_dropped",
    ] {
        assert!(
            drag_src.contains(callback),
            "dock drag module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "dock action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn play_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../play_actions.rs");
    let session_src = include_str!("../play_actions/session.rs");
    let control_src = include_str!("../play_actions/control.rs");

    for delegate in [
        "session::wire_play_session_actions(window, actions);",
        "control::wire_play_control_actions(window, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "play action coordinator must delegate `{delegate}`"
        );
    }

    for callback in ["on_enter_play", "on_exit_play"] {
        assert!(
            session_src.contains(callback),
            "play session module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "play action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_pause_play", "on_step_frame"] {
        assert!(
            control_src.contains(callback),
            "play control module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "play action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn animation_and_timeline_actions_are_package_split() {
    let app_src = include_str!("../../app.rs");
    let action_registry_src = include_str!("../action_registry.rs");
    let animation_actions_src = include_str!("../animation_actions.rs");
    let timeline_actions_src = include_str!("../timeline_actions.rs");
    let timeline_create_src = include_str!("../timeline_actions/create.rs");
    let timeline_edit_src = include_str!("../timeline_actions/edit.rs");
    let timeline_scrub_src = include_str!("../timeline_actions/scrub.rs");
    let floating_forwarders_src = include_str!("../floating_forwarders.rs");
    let timeline_domain_src = format!(
        "{timeline_actions_src}{timeline_create_src}{timeline_edit_src}{timeline_scrub_src}"
    );

    assert!(
        app_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation\")]\nmod animation_actions;"
        ) && app_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\nmod timeline_actions;"
        ),
        "Animation and Timeline action modules must be compiled by their package features"
    );
    assert!(
        action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-animation\")]\nuse super::animation_actions::wire_animation_actions;")
            && action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-animation\")]\n    wire_animation_actions(window, actions);")
            && action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-timeline\")]\nuse super::timeline_actions::wire_timeline_actions;")
            && action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-timeline\")]\n    wire_timeline_actions(window, actions);"),
        "action registry must wire Animation and Timeline callbacks under separate package features"
    );
    for token in [
        "on_create_animation_clip",
        "on_animation_set_sample_rate",
        "on_animation_set_key_duration",
    ] {
        assert!(
            animation_actions_src.contains(token),
            "Animation action module must own `{token}`"
        );
        assert!(
            !timeline_domain_src.contains(token),
            "Timeline action module must not own Animation callback `{token}`"
        );
    }
    assert!(
        timeline_create_src.contains("on_create_timeline")
            && timeline_edit_src.contains("on_timeline_add_track")
            && timeline_scrub_src.contains("on_timeline_scrub"),
        "Timeline action module must own Timeline asset and scrub callbacks"
    );
    for (feature, callback) in [
        (
            "editor-package-acacia-animation",
            "on_animation_set_sample_rate",
        ),
        (
            "editor-package-acacia-animation",
            "on_animation_set_key_duration",
        ),
        (
            "editor-package-acacia-animation",
            "on_create_animation_clip",
        ),
        ("editor-package-acacia-timeline", "on_create_timeline"),
    ] {
        let callback_index = floating_forwarders_src
            .find(callback)
            .unwrap_or_else(|| panic!("floating forwarders must mention `{callback}`"));
        let prefix_start = callback_index.saturating_sub(90);
        assert!(
            floating_forwarders_src[prefix_start..callback_index]
                .contains(&format!("#[cfg(feature = \"{feature}\")]")),
            "floating forwarder `{callback}` must be gated by `{feature}`"
        );
    }
}

#[test]
fn timeline_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../timeline_actions.rs");
    let create_src = include_str!("../timeline_actions/create.rs");
    let edit_src = include_str!("../timeline_actions/edit.rs");
    let scrub_src = include_str!("../timeline_actions/scrub.rs");

    for delegate in [
        "create::wire_timeline_create_actions(window, actions);",
        "edit::wire_timeline_edit_actions(window, actions);",
        "scrub::wire_timeline_scrub_actions(window, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "timeline action coordinator must delegate `{delegate}`"
        );
    }

    assert!(
        create_src.contains("on_create_timeline"),
        "timeline create module must own `on_create_timeline`"
    );
    assert!(
        !coordinator_src.contains("on_create_timeline"),
        "timeline action coordinator must not own `on_create_timeline`"
    );

    for callback in [
        "on_timeline_add_track",
        "on_timeline_add_clip",
        "on_timeline_remove_clip",
        "on_timeline_move_clip",
        "on_timeline_trim_clip",
    ] {
        assert!(
            edit_src.contains(callback),
            "timeline edit module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "timeline action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_timeline_scrub", "on_timeline_scrub_end"] {
        assert!(
            scrub_src.contains(callback),
            "timeline scrub module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "timeline action coordinator must not own `{callback}`"
        );
    }
}
