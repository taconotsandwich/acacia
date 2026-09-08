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

pub(super) fn load_project_editor_declarations(
    project_root: &Path,
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, managed_editor::ManagedEditorLoadError> {
    let assembly = match extra_plugin_assembly {
        Some(path) => Some(path.to_path_buf()),
        None => acacia_editor::project::built_script_assembly(project_root)
            .map_err(|error| managed_editor::ManagedEditorLoadError::Project(error.to_string()))?,
    };
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    ))]
    let managed = Some(managed_editor::default_declaration_producer());
    #[cfg(not(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    )))]
    let managed = None;
    managed_editor::load_project_startup_declarations(project_root, managed, assembly.as_deref())
}

/// Replace the full startup declaration set after either script build succeeds.
/// A failed load leaves the current set and its inspector registrations intact.
pub(super) fn reload_editor_declarations_after_build(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    managed_editor: &Rc<RefCell<ManagedEditorDeclarations>>,
    floating_windows: &FloatingWindows,
    script_assembly_path: Option<&Path>,
) {
    let project_root = std::path::PathBuf::from(session.borrow().project_path());
    let loaded: Result<_, managed_editor::ManagedEditorLoadError> = (|| {
        let manifest = match session.borrow().component_manifest().cloned() {
            Some(manifest) => manifest,
            None => build_builtin_manifest().map_err(|error| {
                managed_editor::ManagedEditorLoadError::Project(error.to_string())
            })?,
        };
        let declarations = load_project_editor_declarations(&project_root, script_assembly_path)?;
        Ok((declarations, manifest))
    })();
    match loaded {
        Ok((declarations, manifest)) => {
            managed_editor::apply_startup_inspector_editors(
                &mut session.borrow_mut(),
                &declarations,
            );
            *managed_editor.borrow_mut() = declarations;
            let declarations = managed_editor.borrow();
            let entries = node_create_menu_entries(&declarations, &manifest);
            let menus = managed_menu_entries(&declarations);
            let bridge = window.global::<EditorBridge>();
            bridge.set_node_create_menu_entries(entries.clone());
            bridge.set_managed_menu_items(menus.clone());
            floating_windows.for_each(|floating| {
                let bridge = floating.global::<EditorBridge>();
                bridge.set_node_create_menu_entries(entries.clone());
                bridge.set_managed_menu_items(menus.clone());
            });
            super::surface_sync::sync_inspector_surfaces(
                window,
                floating_windows,
                &session.borrow().snapshot(),
            );
        }
        Err(err) => {
            push_console_entry_synced(
                window,
                session,
                floating_windows,
                ConsoleEntry::warn(
                    format!("Reloading editor plugins after script rebuild failed: {err}"),
                    "editor extensions",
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
