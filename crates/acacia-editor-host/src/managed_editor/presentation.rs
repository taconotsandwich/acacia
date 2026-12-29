use super::{ManagedEditorDeclarations, ShortcutChord};
use acacia_editor::dock::controller::ManagedPanelDescriptor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeCreateMenuEntry {
    pub id: String,
    pub title: String,
    pub dimension: String,
    /// The command the entry runs in place of creating the node, as a
    /// `[MenuItem("Create/...")]` lowers.
    pub command_id: Option<String>,
    /// False while the command's validator disables it.
    pub enabled: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedMenuEntry {
    pub title: String,
    pub command_id: String,
    pub unavailable: Option<String>,
    /// False while the command's validator disables it.
    pub enabled: bool,
    /// The chord that runs the command anywhere in the editor.
    pub shortcut: Option<ShortcutChord>,
    /// Optional asset file extensions (lowercased with leading `.`) that limit
    /// an `Assets/...` entry to matching assets.
    pub extensions: Vec<String>,
}

/// Whether `path` matches one of `extensions`. An empty `extensions` slice
/// matches every path (including no selection); non-empty filters require a
/// selected path whose filename ends with one of the declared extensions.
pub fn asset_path_matches_extensions(extensions: &[String], path: Option<&str>) -> bool {
    if extensions.is_empty() {
        return true;
    }
    let Some(path) = path else {
        return false;
    };
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    extensions.iter().any(|extension| {
        let lower = extension.to_ascii_lowercase();
        let suffix = if lower.starts_with('.') {
            lower
        } else {
            format!(".{lower}")
        };
        file_name.len() > suffix.len() && file_name.ends_with(&suffix)
    })
}

impl ManagedMenuEntry {
    /// Whether this entry applies to `path`. Entries without extension filters
    /// match every path (including no selection); filtered entries require a
    /// selected path whose filename ends with one of the declared extensions.
    pub fn matches_asset_path(&self, path: Option<&str>) -> bool {
        asset_path_matches_extensions(&self.extensions, path)
    }
}

/// A declared shortcut: its command, its chord, and the window it is limited
/// to, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub command_id: String,
    pub chord: ShortcutChord,
    pub context: Option<String>,
    /// False while the command's validator disables it.
    pub enabled: bool,
}

pub fn node_create_menu_entries(
    declarations: &ManagedEditorDeclarations,
    manifest: &acacia_api_manifest::DescriptorManifest,
) -> Vec<NodeCreateMenuEntry> {
    let mut entries = declarations
        .node_creations
        .iter()
        .filter(|entry| node_create_entry_supported(entry, manifest))
        .map(|entry| {
            (
                entry.order,
                entry.menu_title(),
                NodeCreateMenuEntry {
                    id: String::from(entry.id.as_str()),
                    title: entry.menu_title(),
                    dimension: String::from(entry.dimension.as_str()),
                    command_id: entry.command_id.clone(),
                    enabled: true,
                },
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    entries.into_iter().map(|(_, _, entry)| entry).collect::<Vec<_>>()
}

fn node_create_entry_supported(
    entry: &super::NodeCreationDeclaration,
    manifest: &acacia_api_manifest::DescriptorManifest,
) -> bool {
    let supports_dimension = match acacia_node::engine::node_dimension_from_serialized_key(&entry.dimension) {
        Some(acacia_editor::state::NodeDimension::General) => true,
        Some(acacia_editor::state::NodeDimension::D2) => manifest_has_component(manifest, "Transform2D"),
        Some(acacia_editor::state::NodeDimension::D3) => manifest_has_component(manifest, "Transform3D"),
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
        .any(|component| component.name == name || component.key.as_str() == name)
}

pub fn managed_menu_entries(declarations: &ManagedEditorDeclarations) -> Vec<ManagedMenuEntry> {
    let items = declarations
        .menu_items
        .iter()
        .map(|item| (item.order, &item.path, &item.command_id, &[][..]));
    menu_entries(declarations, items)
}

/// The `Assets/...` entries: asset actions that run a command.
pub fn managed_asset_menu_entries(declarations: &ManagedEditorDeclarations) -> Vec<ManagedMenuEntry> {
    let items = declarations.asset_actions.iter().filter_map(|action| {
        let command_id = action.command_id.as_ref()?;
        Some((
            action.order,
            &action.menu_path,
            command_id,
            action.extensions.as_slice(),
        ))
    });
    menu_entries(declarations, items)
}

fn menu_entries<'a>(
    declarations: &ManagedEditorDeclarations,
    items: impl Iterator<Item = (i32, &'a String, &'a String, &'a [String])>,
) -> Vec<ManagedMenuEntry> {
    let mut entries = items
        .filter(|(_, _, command_id, _)| declarations.commands.iter().any(|command| &command.id == *command_id))
        .map(|(order, path, command_id, extensions)| {
            (
                order,
                path.clone(),
                ManagedMenuEntry {
                    title: path.clone(),
                    command_id: command_id.clone(),
                    unavailable: None,
                    enabled: true,
                    shortcut: global_shortcut(declarations, command_id),
                    extensions: extensions.to_vec(),
                },
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    entries.into_iter().map(|(_, _, entry)| entry).collect::<Vec<_>>()
}

/// Every declared command, with its global shortcut when one is declared.
pub fn managed_command_entries(declarations: &ManagedEditorDeclarations) -> Vec<ManagedMenuEntry> {
    let mut entries = declarations
        .commands
        .iter()
        .map(|command| {
            let title = if command.display_name.trim().is_empty() {
                command.id.clone()
            } else {
                command.display_name.clone()
            };
            ManagedMenuEntry {
                title,
                command_id: command.id.clone(),
                unavailable: None,
                enabled: true,
                shortcut: global_shortcut(declarations, &command.id),
                extensions: Vec::new(),
            }
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.command_id.cmp(&b.command_id)));
    entries
}

fn global_shortcut(declarations: &ManagedEditorDeclarations, command_id: &str) -> Option<ShortcutChord> {
    declarations
        .shortcuts
        .iter()
        .filter(|shortcut| shortcut.command_id == command_id && shortcut.context.is_none())
        .find_map(|shortcut| ShortcutChord::parse(&shortcut.shortcut).ok())
}

/// Every declared shortcut whose chord parses; the declarations were
/// validated, so that is all of them.
pub fn shortcut_entries(declarations: &ManagedEditorDeclarations) -> Vec<ShortcutEntry> {
    declarations
        .shortcuts
        .iter()
        .filter_map(|shortcut| {
            Some(ShortcutEntry {
                command_id: shortcut.command_id.clone(),
                chord: ShortcutChord::parse(&shortcut.shortcut).ok()?,
                context: shortcut.context.clone(),
                enabled: true,
            })
        })
        .collect()
}

pub fn managed_window_panels(declarations: &ManagedEditorDeclarations) -> Vec<ManagedPanelDescriptor> {
    let mut panels = declarations
        .windows
        .iter()
        .map(|window| {
            let (default_region, default_floating) = managed_window_dock_defaults(window.default_dock_area.as_str());
            ManagedPanelDescriptor {
                id: window.id.clone(),
                title: window.title.clone(),
                closable: true,
                role: acacia_editor::dock::registry::role_for_region(default_region),
                default_region,
                default_floating,
                min_size: None,
                max_size: None,
            }
        })
        .collect::<Vec<_>>();
    panels.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.id.cmp(&b.id)));
    panels
}

fn managed_window_dock_defaults(area: &str) -> (acacia_editor::dock::registry::Region, bool) {
    match area {
        "Left" => (acacia_editor::dock::registry::Region::Left, false),
        "Right" => (acacia_editor::dock::registry::Region::Right, false),
        "Top" => (acacia_editor::dock::registry::Region::Top, false),
        "Bottom" => (acacia_editor::dock::registry::Region::Bottom, false),
        "Center" => (acacia_editor::dock::registry::Region::Center, false),
        "Floating" => (acacia_editor::dock::registry::Region::Center, true),
        _ => unreachable!("managed editor declarations validate dock areas"),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditorDeclarationSnapshot {
    pub nodes: Vec<NodeCreateMenuEntry>,
    pub menus: Vec<ManagedMenuEntry>,
    /// The `Assets/...` menu entries, for the top Assets menu.
    pub asset_menus: Vec<ManagedMenuEntry>,
    /// Every declared command, for command palette search beyond menus.
    pub commands: Vec<ManagedMenuEntry>,
    pub shortcuts: Vec<ShortcutEntry>,
    pub windows: Vec<RegisteredWindowView>,
    /// The overlays each open viewport holds.
    pub overlays: Vec<crate::editor_services::PresentedOverlay>,
    /// The settings page Project Settings shows.
    pub settings_page: Option<crate::editor_services::PresentedSettingsPage>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegisteredWindowView {
    pub id: String,
    pub declaration_id: String,
    /// The human-readable title shown in tabs and the command palette.
    pub title: String,
    pub instance: u64,
    pub error: Option<String>,
    /// The project-relative document the open window presents in its panel.
    pub document: Option<String>,
    /// How many repaints the open window requested; a change republishes it.
    pub repaints: u64,
}

fn resolved_window_title(
    declarations: &ManagedEditorDeclarations,
    id: &str,
    declaration_id: &str,
    runtime_title: &str,
) -> String {
    if !runtime_title.trim().is_empty() {
        return runtime_title.to_owned();
    }
    declarations
        .windows
        .iter()
        .find(|window| window.id == declaration_id)
        .map(|window| window.title.as_str())
        .filter(|title| !title.trim().is_empty())
        .unwrap_or(id)
        .to_owned()
}

impl EditorDeclarationSnapshot {
    pub fn from_services(services: &crate::editor_services::EditorServices) -> Self {
        let session = services.session().borrow();
        let declarations = services.managed_editor().borrow();
        let menu = |mut entry: ManagedMenuEntry| {
            entry.unavailable = services
                .extension_command_availability(&entry.command_id)
                .err()
                .map(|error| error.to_string());
            entry.enabled = services.extension_command_enabled(&entry.command_id);
            entry
        };
        Self {
            windows: services
                .extension_window_ids()
                .into_iter()
                .map(|id| {
                    let content = services.extension_window_content(&id).unwrap_or_default();
                    let declaration_id = if content.declaration_id.is_empty() {
                        id.clone()
                    } else {
                        content.declaration_id
                    };
                    let title = resolved_window_title(&declarations, &id, &declaration_id, &content.title);
                    RegisteredWindowView {
                        title,
                        declaration_id,
                        error: services.extension_window_error(&id),
                        id,
                        instance: content.instance,
                        document: content.document,
                        repaints: content.repaints,
                    }
                })
                .collect(),
            nodes: session
                .component_manifest()
                .map(|manifest| node_create_menu_entries(&declarations, manifest))
                .unwrap_or_default()
                .into_iter()
                .map(|mut entry| {
                    entry.enabled = entry
                        .command_id
                        .as_deref()
                        .is_none_or(|id| services.extension_command_enabled(id));
                    entry
                })
                .collect(),
            menus: managed_menu_entries(&declarations).into_iter().map(menu).collect(),
            asset_menus: managed_asset_menu_entries(&declarations)
                .into_iter()
                .map(menu)
                .collect(),
            commands: managed_command_entries(&declarations).into_iter().map(menu).collect(),
            overlays: services.viewport_overlays(),
            settings_page: services.settings_page(),
            shortcuts: shortcut_entries(&declarations)
                .into_iter()
                .map(|mut entry| {
                    entry.enabled = services.extension_command_enabled(&entry.command_id);
                    entry
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed_editor::{CommandDeclaration, EditorWindowDeclaration, ShortcutDeclaration};

    #[test]
    fn managed_command_entries_carry_titles_and_global_shortcuts() {
        let declarations = ManagedEditorDeclarations {
            commands: vec![
                CommandDeclaration {
                    id: "studio.beta".into(),
                    display_name: "Beta Action".into(),
                    category: "Tools".into(),
                    description: String::new(),
                },
                CommandDeclaration {
                    id: "studio.blank".into(),
                    display_name: "   ".into(),
                    category: "Tools".into(),
                    description: String::new(),
                },
            ],
            shortcuts: vec![
                ShortcutDeclaration {
                    command_id: "studio.beta".into(),
                    shortcut: "F9".into(),
                    context: None,
                },
                ShortcutDeclaration {
                    command_id: "studio.blank".into(),
                    shortcut: "F8".into(),
                    context: Some("studio.window".into()),
                },
            ],
            ..Default::default()
        };

        let entries = managed_command_entries(&declarations);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "Beta Action");
        assert_eq!(entries[0].command_id, "studio.beta");
        assert_eq!(entries[0].shortcut, Some(ShortcutChord::parse("F9").unwrap()));
        assert_eq!(entries[1].title, "studio.blank");
        assert_eq!(entries[1].shortcut, None);
    }

    #[test]
    fn resolved_window_title_prefers_runtime_then_declared_then_id() {
        let declarations = ManagedEditorDeclarations {
            windows: vec![EditorWindowDeclaration {
                id: "studio.tool".into(),
                title: "Declared Tool".into(),
                category: "Tools".into(),
                default_dock_area: "Right".into(),
                instances: Default::default(),
                opens: Vec::new(),
            }],
            ..Default::default()
        };

        assert_eq!(
            resolved_window_title(&declarations, "studio.tool#2", "studio.tool", "Runtime Title"),
            "Runtime Title"
        );
        assert_eq!(
            resolved_window_title(&declarations, "studio.tool#2", "studio.tool", "   "),
            "Declared Tool"
        );
        assert_eq!(
            resolved_window_title(&declarations, "studio.unknown", "studio.unknown", ""),
            "studio.unknown"
        );
    }

    #[test]
    fn asset_path_matches_extensions_handles_slashes_case_and_empty_filters() {
        let empty: Vec<String> = Vec::new();
        assert!(asset_path_matches_extensions(&empty, None));
        assert!(asset_path_matches_extensions(&empty, Some("assets/icon.png")));

        let filters = vec![".txt".to_string(), "md".to_string()];
        assert!(!asset_path_matches_extensions(&filters, None));
        assert!(!asset_path_matches_extensions(&filters, Some("assets/.txt")));
        assert!(!asset_path_matches_extensions(&filters, Some("assets/icon.png")));
        assert!(asset_path_matches_extensions(&filters, Some("assets/notes/README.TXT")));
        assert!(asset_path_matches_extensions(&filters, Some("assets\\notes\\guide.md")));
    }
}
