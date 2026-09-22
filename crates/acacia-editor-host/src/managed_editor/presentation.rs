use super::ManagedEditorDeclarations;
use acacia_editor::dock::controller::ManagedPanelDescriptor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeCreateMenuEntry {
    pub id: String,
    pub title: String,
    pub dimension: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedMenuEntry {
    pub title: String,
    pub command_id: String,
    pub unavailable: Option<String>,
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
                    title: String::from(entry.menu_title()),
                    dimension: String::from(entry.dimension.as_str()),
                },
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    entries
        .into_iter()
        .map(|(_, _, entry)| entry)
        .collect::<Vec<_>>()
}

fn node_create_entry_supported(
    entry: &super::NodeCreationDeclaration,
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

pub fn managed_menu_entries(declarations: &ManagedEditorDeclarations) -> Vec<ManagedMenuEntry> {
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
                            title: String::from(item.path.as_str()),
                            command_id: String::from(command.id.as_str()),
                            unavailable: None,
                        },
                    )
                })
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    entries
        .into_iter()
        .map(|(_, _, entry)| entry)
        .collect::<Vec<_>>()
}

pub fn managed_window_panels(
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
                role: acacia_editor::dock::registry::role_for_region(default_region),
                default_region,
                default_floating,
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
    pub windows: Vec<RegisteredWindowView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredWindowView {
    pub id: String,
    pub error: Option<String>,
}

impl EditorDeclarationSnapshot {
    pub fn from_services(services: &crate::editor_services::EditorServices) -> Self {
        let session = services.session().borrow();
        let declarations = services.managed_editor().borrow();
        Self {
            windows: declarations
                .windows
                .iter()
                .map(|window| RegisteredWindowView {
                    id: window.id.clone(),
                    error: services.extension_window_error(&window.id),
                })
                .collect(),
            nodes: session
                .component_manifest()
                .map(|manifest| node_create_menu_entries(&declarations, manifest))
                .unwrap_or_default(),
            menus: managed_menu_entries(&declarations)
                .into_iter()
                .map(|mut entry| {
                    entry.unavailable = services
                        .extension_command_availability(&entry.command_id)
                        .err();
                    entry
                })
                .collect(),
        }
    }
}
