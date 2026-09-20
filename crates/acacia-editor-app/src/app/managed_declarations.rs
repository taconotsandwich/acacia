use slint::{ComponentHandle, ModelRc, VecModel};

use crate::managed_editor::ManagedEditorDeclarations;
use crate::{EditorBridge, MainWindow, ManagedMenuEntry, NodeCreateMenuEntry};
pub(super) use acacia_editor_host::managed_editor::presentation::managed_window_panels;

use super::floating_windows::FloatingWindows;

pub(super) fn sync_editor_declarations(
    window: &MainWindow,
    declarations: &ManagedEditorDeclarations,
    floating_windows: &FloatingWindows,
    manifest: &acacia_api_manifest::DescriptorManifest,
) {
    let entries = node_create_menu_entries(declarations, manifest);
    let menus = managed_menu_entries(declarations);
    let bridge = window.global::<EditorBridge>();
    bridge.set_node_create_menu_entries(entries.clone());
    bridge.set_managed_menu_items(menus.clone());
    floating_windows.for_each(|floating| {
        let bridge = floating.global::<EditorBridge>();
        bridge.set_node_create_menu_entries(entries.clone());
        bridge.set_managed_menu_items(menus.clone());
    });
}

pub(super) fn node_create_menu_entries(
    declarations: &ManagedEditorDeclarations,
    manifest: &acacia_api_manifest::DescriptorManifest,
) -> ModelRc<NodeCreateMenuEntry> {
    ModelRc::new(VecModel::from(
        acacia_editor_host::managed_editor::presentation::node_create_menu_entries(
            declarations,
            manifest,
        )
        .into_iter()
        .map(|row| NodeCreateMenuEntry {
            id: row.id.into(),
            title: row.title.into(),
            dimension: row.dimension.into(),
        })
        .collect::<Vec<_>>(),
    ))
}
pub(super) fn managed_menu_entries(
    declarations: &ManagedEditorDeclarations,
) -> ModelRc<ManagedMenuEntry> {
    ModelRc::new(VecModel::from(
        acacia_editor_host::managed_editor::presentation::managed_menu_entries(declarations)
            .into_iter()
            .map(|row| ManagedMenuEntry {
                title: row.title.into(),
                command_id: row.command_id.into(),
            })
            .collect::<Vec<_>>(),
    ))
}
