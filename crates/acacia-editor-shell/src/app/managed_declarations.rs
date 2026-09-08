use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_manifest::build_builtin_manifest;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::dock::{self, bind::ManagedPanelDescriptor};
use crate::managed_editor::{self, ManagedEditorDeclarations};
use crate::{EditorBridge, MainWindow, ManagedMenuEntry, NodeCreateMenuEntry};

use super::console::push_console_entry_synced;
use super::floating_windows::FloatingWindows;

pub(super) fn load_managed_editor_declarations(
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, managed_editor::ManagedEditorLoadError> {
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    ))]
    {
        managed_editor::load_startup_declarations(extra_plugin_assembly)
    }

    #[cfg(not(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    )))]
    {
        let _ = extra_plugin_assembly;
        Ok(ManagedEditorDeclarations::default())
    }
}

/// Reload the managed editor session after a successful Build Scripts
/// completion (dogfood finding E23): the freshly compiled project script
/// assembly may define an `EditorPlugin` subclass that registers Managed-menu
/// commands, which is otherwise never discoverable (an `EditorPlugin` authored
/// in project scripts can only be found once its assembly exists on disk; see
/// [`load_managed_editor_declarations`]). Re-pushes the refreshed Managed menu
/// and Node > Create entries to the bridge. A reload failure does not fail the
/// (already-succeeded) script build -- it is logged as a console warning and
/// the previous declarations are left in place.
pub(super) fn reload_managed_editor_declarations_after_build(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    managed_editor: &Rc<RefCell<ManagedEditorDeclarations>>,
    floating_windows: &FloatingWindows,
    script_assembly_path: &Path,
) {
    match load_managed_editor_declarations(Some(script_assembly_path)) {
        Ok(declarations) => {
            let manifest = session.borrow().component_manifest().cloned();
            let manifest = match manifest {
                Some(manifest) => manifest,
                None => match build_builtin_manifest() {
                    Ok(manifest) => manifest,
                    Err(err) => {
                        push_console_entry_synced(
                            window,
                            session,
                            floating_windows,
                            ConsoleEntry::warn(
                                format!(
                                    "Reloading managed editor plugins after Build Scripts failed: {err}"
                                ),
                                "managed editor",
                            ),
                        );
                        return;
                    }
                },
            };
            *managed_editor.borrow_mut() = declarations;
            let bridge = window.global::<EditorBridge>();
            let declarations = managed_editor.borrow();
            bridge.set_node_create_menu_entries(node_create_menu_entries(&declarations, &manifest));
            bridge.set_managed_menu_items(managed_menu_entries(&declarations));
        }
        Err(err) => {
            push_console_entry_synced(
                window,
                session,
                floating_windows,
                ConsoleEntry::warn(
                    format!("Reloading managed editor plugins after Build Scripts failed: {err}"),
                    "managed editor",
                ),
            );
        }
    }
}

pub(super) fn node_create_menu_entries(
    declarations: &ManagedEditorDeclarations,
    manifest: &acacia_api_manifest::DescriptorManifest,
) -> ModelRc<NodeCreateMenuEntry> {
    let mut entries = declarations
        .node_creations
        .iter()
        .filter(|entry| node_create_entry_supported(entry, manifest))
        .map(|entry| {
            (
                entry.order,
                entry.menu_title(),
                NodeCreateMenuEntry {
                    id: SharedString::from(entry.id.as_str()),
                    title: SharedString::from(entry.menu_title()),
                    dimension: SharedString::from(entry.dimension.as_str()),
                },
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ModelRc::new(VecModel::from(
        entries
            .into_iter()
            .map(|(_, _, entry)| entry)
            .collect::<Vec<_>>(),
    ))
}

fn node_create_entry_supported(
    entry: &managed_editor::NodeCreationDeclaration,
    manifest: &acacia_api_manifest::DescriptorManifest,
) -> bool {
    let supports_dimension =
        match acacia_editor::state::NodeDimension::from_serialized_key(&entry.dimension) {
            Some(acacia_editor::state::NodeDimension::General) => true,
            Some(acacia_editor::state::NodeDimension::D2) => {
                manifest_has_component(manifest, "LocalTransform2D")
            }
            Some(acacia_editor::state::NodeDimension::D3) => {
                manifest_has_component(manifest, "LocalTransform3D")
            }
            None => false,
        };
    supports_dimension
        && entry
            .component_names()
            .into_iter()
            .all(|name| manifest_has_component(manifest, name))
}

fn manifest_has_component(manifest: &acacia_api_manifest::DescriptorManifest, name: &str) -> bool {
    manifest
        .components
        .iter()
        .any(|component| component.name == name)
}

pub(super) fn managed_menu_entries(
    declarations: &ManagedEditorDeclarations,
) -> ModelRc<ManagedMenuEntry> {
    let mut entries = declarations
        .menu_items
        .iter()
        .filter_map(|item| {
            declarations
                .commands
                .iter()
                .find(|command| command.id == item.command_id)
                .map(|command| {
                    (
                        item.order,
                        item.path.clone(),
                        ManagedMenuEntry {
                            title: SharedString::from(item.path.as_str()),
                            command_id: SharedString::from(command.id.as_str()),
                        },
                    )
                })
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ModelRc::new(VecModel::from(
        entries
            .into_iter()
            .map(|(_, _, entry)| entry)
            .collect::<Vec<_>>(),
    ))
}

pub(super) fn managed_window_panels(
    declarations: &ManagedEditorDeclarations,
) -> Vec<ManagedPanelDescriptor> {
    let mut panels = declarations
        .windows
        .iter()
        .map(|window| {
            let (default_region, default_floating) =
                managed_window_dock_defaults(window.default_dock_area.as_str());
            ManagedPanelDescriptor {
                id: window.id.clone(),
                title: window.title.clone(),
                closable: true,
                role: dock::registry::role_for_region(default_region),
                default_region,
                default_floating,
            }
        })
        .collect::<Vec<_>>();
    panels.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.id.cmp(&b.id)));
    panels
}

fn managed_window_dock_defaults(area: &str) -> (dock::registry::Region, bool) {
    match area {
        "Left" => (dock::registry::Region::Left, false),
        "Right" => (dock::registry::Region::Right, false),
        "Top" => (dock::registry::Region::Top, false),
        "Bottom" => (dock::registry::Region::Bottom, false),
        "Center" => (dock::registry::Region::Center, false),
        "Floating" => (dock::registry::Region::Center, true),
        _ => unreachable!("managed editor declarations validate dock areas"),
    }
}

pub(super) fn is_managed_window_id(declarations: &ManagedEditorDeclarations, panel: &str) -> bool {
    declarations.windows.iter().any(|window| window.id == panel)
}
