use acacia_core::Resource;
use acacia_editor::session::AssetCreation;
use acacia_editor_host::{managed_editor::presentation::EditorDeclarationSnapshot, session_thread::SessionHandle};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct EditorAuthoring {
    pub declarations: EditorDeclarationSnapshot,
    pub(crate) reported_shortcut_overrides: std::collections::BTreeSet<(String, Option<String>, String)>,
}
impl Resource for EditorAuthoring {}

pub fn execute(action: &str, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
    use crate::actions::ShellActionError;
    if let Some(command) = action.strip_prefix("managed:") {
        let command = command.to_owned();
        return Some(
            session
                .with_services(move |services| {
                    services
                        .execute_extension_command(&command)
                        .map_err(|error| ShellActionError::ExtensionService(Box::new(error)))
                })
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    if let Some(id) = action.strip_prefix("overlay:") {
        let id = id.to_owned();
        return Some(
            session
                .with_services(move |services| {
                    let displayed = services
                        .viewport_overlays()
                        .iter()
                        .find(|overlay| overlay.id == id)
                        .is_some_and(|overlay| overlay.displayed);
                    services
                        .set_overlay_displayed(&id, !displayed)
                        .map_err(|error| ShellActionError::ExtensionService(Box::new(error)))
                })
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    if let Some(key) = action.strip_prefix("node:") {
        let key = key.to_owned();
        return Some(
            session
                .with_services(move |services| {
                    // A `[MenuItem("Create/...")]` entry runs its command.
                    let command = services
                        .managed_editor()
                        .borrow()
                        .node_creations
                        .iter()
                        .find(|entry| entry.id == key)
                        .and_then(|entry| entry.command_id.clone());
                    if let Some(command) = command {
                        return services
                            .execute_extension_command(&command)
                            .map_err(|error| ShellActionError::ExtensionService(Box::new(error)));
                    }
                    let mut session = services.session().borrow_mut();
                    let result = acacia_editor_host::managed_editor::create_node_from_declaration(
                        &mut session,
                        &services.managed_editor().borrow(),
                        &key,
                    );
                    services.render().refresh_editor(&mut session, &result.refresh_hints);
                    crate::actions::result(result)
                })
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    if action == "frame-selected" {
        return Some(
            session
                .with_services(|services| {
                    acacia_editor_host::viewport_input::frame_selection(
                        &mut services.session().borrow_mut(),
                        services.render(),
                    );
                    Ok(())
                })
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    if let Some(shape) = action.strip_prefix("primitive-node:") {
        let shape = shape.to_owned();
        return Some(
            session
                .command(move |session| session.create_default_primitive_mesh_node(&shape))
                .map(crate::actions::result)
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    if action == "asset:reimport-stale" {
        // Finding them reads every source, so the window does not wait for it.
        session.submit_services(|services| services.start_stale_asset_import().result);
        return Some(Ok(()));
    }
    let key = action.strip_prefix("asset:")?.to_owned();
    // Creating an asset imports it, which takes seconds; the window keeps
    // drawing meanwhile, and the result is reported when it arrives.
    session.submit(move |session| {
        let creation = match key.as_str() {
            "folder" => return session.create_and_select_asset_folder(),
            "refresh" => return session.refresh_assets(),
            "material" => AssetCreation::Material,
            "animation" => AssetCreation::AnimationClip,
            "sprite-clip" => AssetCreation::SpriteClip,
            "timeline" => AssetCreation::Timeline,
            "tween" => AssetCreation::Tween,
            key if acacia_editor_protocol::editor_registry()
                .entries::<acacia_editor::package::NewAssetTemplateProvider>()
                .iter()
                .any(|provider| provider.kind == key) =>
            {
                AssetCreation::Template {
                    kind: key,
                    template: "",
                }
            }
            "script" => AssetCreation::Script,
            key if key.starts_with("data:") => AssetCreation::Data(&key[5..]),
            key if key.starts_with("graph:") => AssetCreation::Template {
                kind: "graph",
                template: &key[6..],
            },
            key if key.starts_with("primitive:") => AssetCreation::Template {
                kind: "primitive-mesh",
                template: &key[10..],
            },
            _ => {
                return acacia_editor::session::EditorCommandResult::failed(
                    "Unknown asset creation command.",
                    "assets",
                    acacia_editor::session::EditorCommandErrorKind::Validation,
                    Vec::new(),
                );
            }
        };
        session.create_and_select_asset(creation)
    });
    Some(Ok(()))
}
