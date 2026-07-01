use std::collections::BTreeMap;

use super::super::{object, EditorHostValue, EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION};

#[path = "descriptors/application.rs"]
mod application;
#[path = "descriptors/assets.rs"]
mod assets;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d",
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d"
))]
#[path = "descriptors/authoring.rs"]
mod authoring;
#[path = "descriptors/build.rs"]
mod build;
#[path = "descriptors/diagnostics.rs"]
mod diagnostics;
#[path = "descriptors/headless.rs"]
mod headless;
#[path = "descriptors/inspection.rs"]
mod inspection;
#[path = "descriptors/jobs.rs"]
mod jobs;
#[path = "descriptors/launcher.rs"]
mod launcher;
#[path = "descriptors/packages.rs"]
mod packages;
#[path = "descriptors/undo.rs"]
mod undo;
#[path = "descriptors/world.rs"]
mod world;
#[path = "descriptors/world_document.rs"]
mod world_document;

type DescriptorProvider = fn(&str) -> Option<EditorHostValue>;

const DESCRIPTOR_PROVIDERS: &[DescriptorProvider] = &[
    headless::descriptor,
    application::descriptor,
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d",
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-render3d"
    ))]
    authoring::descriptor,
    world_document::descriptor,
    build::descriptor,
    packages::descriptor,
    launcher::descriptor,
    assets::descriptor,
    undo::descriptor,
    world::descriptor,
    inspection::descriptor,
    diagnostics::descriptor,
    jobs::descriptor,
];

pub(in crate::host) const SUPPORTED_ROUTES: &[&str] = &[
    "Acacia.Editor.Headless.Snapshot",
    "Acacia.Editor.Headless.DescribeRoute",
    "Acacia.Editor.Headless.DescribeRoutes",
    "Acacia.Editor.EditorApplication.Session",
    "Acacia.Editor.EditorApplication.PlayModeState",
    "Acacia.Editor.EditorApplication.EnterPlayMode",
    "Acacia.Editor.EditorApplication.PausePlayMode",
    "Acacia.Editor.EditorApplication.StepFrame",
    "Acacia.Editor.EditorApplication.ExitPlayMode",
    "Acacia.Editor.EditorApplication.PlayStateSnapshot",
    "Acacia.Editor.EditorApplication.SendCommand",
    "Acacia.Editor.EditorApplication.SendInput",
    "Acacia.Editor.EditorApplication.SendPointer",
    "Acacia.Editor.EditorApplication.RenderFrame",
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    "Acacia.Editor.Authoring.Navigation.Bake",
    #[cfg(feature = "editor-package-acacia-render3d")]
    "Acacia.Editor.Authoring.Lighting.BakeProbes",
    #[cfg(feature = "editor-package-acacia-render")]
    "Acacia.Editor.Authoring.ShaderGraph.Compile",
    "Acacia.Editor.EditorApplication.SaveCurrentWorld",
    "Acacia.Editor.EditorApplication.SaveAll",
    "Acacia.Editor.EditorApplication.RepaintAll",
    "Acacia.Editor.Build.BuildScripts",
    "Acacia.Editor.Scripting.ScriptReloadState",
    "Acacia.Editor.Scripting.SetScriptChangePolicy",
    "Acacia.Editor.Scripting.ReloadScripts",
    "Acacia.Editor.Scripting.LockScriptReload",
    "Acacia.Editor.Scripting.UnlockScriptReload",
    "Acacia.Editor.Build.BuildPlayer",
    "Acacia.Editor.Build.CreateScript",
    "Acacia.Editor.Packages.EnginePackages.GetPackages",
    "Acacia.Editor.Packages.EnginePackages.SetEnabled",
    "Acacia.Editor.World.WorldDocument.Current",
    "Acacia.Editor.World.WorldDocument.New",
    "Acacia.Editor.World.WorldDocument.Open",
    "Acacia.Editor.World.WorldDocument.Save",
    "Acacia.Editor.World.WorldDocument.SaveAs",
    "Acacia.Editor.World.WorldDocument.Close",
    "Acacia.Editor.World.WorldDocument.Path",
    "Acacia.Editor.World.WorldDocument.Name",
    "Acacia.Editor.World.WorldDocument.IsDirty",
    "Acacia.Editor.World.WorldDocument.Roots",
    "Acacia.Editor.Launcher.Launcher.RecentProjects",
    "Acacia.Editor.Launcher.Launcher.Settings",
    "Acacia.Editor.Launcher.Launcher.ValidateProjectPath",
    "Acacia.Editor.Launcher.Launcher.OpenProject",
    "Acacia.Editor.Launcher.Launcher.CreateProject",
    "Acacia.Editor.Launcher.Launcher.RegisterExistingProject",
    "Acacia.Editor.Launcher.Launcher.RemoveRecentProject",
    "Acacia.Editor.Assets.EditorAssets.Import",
    #[cfg(feature = "editor-package-acacia-render3d")]
    "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh",
    #[cfg(feature = "editor-package-acacia-render")]
    "Acacia.Editor.Assets.EditorAssets.CreateMaterial",
    "Acacia.Editor.Assets.EditorAssets.CreateDataAsset",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.Assets.EditorAssets.CreateUIDocument",
    #[cfg(feature = "editor-package-acacia-animation")]
    "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip",
    #[cfg(feature = "editor-package-acacia-timeline")]
    "Acacia.Editor.Assets.EditorAssets.CreateTimeline",
    "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters",
    "Acacia.Editor.Assets.ManagedAssetImporter.Commit",
    "Acacia.Editor.Assets.EditorAssets.Refresh",
    "Acacia.Editor.Assets.EditorAssets.GetFolders",
    "Acacia.Editor.Assets.EditorAssets.GetAssets",
    "Acacia.Editor.Assets.EditorAssets.GetAsset",
    "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath",
    "Acacia.Editor.Assets.EditorAssets.GetPath",
    "Acacia.Editor.Assets.EditorAssets.Search",
    "Acacia.Editor.Assets.EditorAssets.GetPreview",
    "Acacia.Editor.Assets.EditorAssets.GetDependencies",
    "Acacia.Editor.Assets.EditorAssets.Reimport",
    "Acacia.Editor.Assets.EditorAssets.Rename",
    "Acacia.Editor.Assets.EditorAssets.Move",
    "Acacia.Editor.Assets.EditorAssets.Delete",
    "Acacia.Editor.Assets.EditorAssets.CreateFolder",
    "Acacia.Editor.Assets.EditorAssets.DeleteFolder",
    "Acacia.Editor.Assets.EditorAssets.GetLabels",
    "Acacia.Editor.Assets.EditorAssets.SetLabels",
    "Acacia.Editor.Assets.EditorAssets.SetField",
    "Acacia.Editor.Assets.NodeAssets.SetNodeField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.Assets.CssAssets.SetStylesheetField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.SetElementField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.SetStylesheetField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.SetStyleProperty",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.InsertElementTemplate",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds",
    "Acacia.Editor.Assets.EditorAssets.StartAssetEditing",
    "Acacia.Editor.Assets.EditorAssets.StopAssetEditing",
    "Acacia.Editor.Undo.EditorUndo.CanUndo",
    "Acacia.Editor.Undo.EditorUndo.CanRedo",
    "Acacia.Editor.Undo.EditorUndo.NextUndoLabel",
    "Acacia.Editor.Undo.EditorUndo.NextRedoLabel",
    "Acacia.Editor.Undo.EditorUndo.Undo",
    "Acacia.Editor.Undo.EditorUndo.Redo",
    "Acacia.Editor.World.Selection.Nodes",
    "Acacia.Editor.World.Selection.Active",
    "Acacia.Editor.World.Selection.Set",
    "Acacia.Editor.World.Selection.Clear",
    "Acacia.Editor.World.WorldNodes.GetRootNodes",
    "Acacia.Editor.World.WorldNodes.GetChildren",
    "Acacia.Editor.World.WorldNodes.GetNode",
    "Acacia.Editor.World.WorldNodes.Rename",
    "Acacia.Editor.World.WorldNodes.CreateNode",
    "Acacia.Editor.World.WorldNodes.Duplicate",
    "Acacia.Editor.World.WorldNodes.Delete",
    "Acacia.Editor.World.WorldNodes.Reparent",
    "Acacia.Editor.World.WorldNodes.Reorder",
    "Acacia.Editor.World.WorldNodes.SetEnabled",
    "Acacia.Editor.World.WorldNodes.GetTransform2D",
    "Acacia.Editor.World.WorldNodes.SetTransform2D",
    "Acacia.Editor.World.WorldNodes.GetTransform3D",
    "Acacia.Editor.World.WorldNodes.SetTransform3D",
    "Acacia.Editor.World.WorldNodes.FindByName",
    "Acacia.Editor.Inspection.Inspector.Inspect",
    "Acacia.Editor.Inspection.Inspector.GetComponentSchemas",
    "Acacia.Editor.Inspection.Inspector.GetAttachableComponents",
    "Acacia.Editor.Inspection.Inspector.AttachComponent",
    "Acacia.Editor.Inspection.Inspector.RemoveComponent",
    "Acacia.Editor.Inspection.Inspector.GetAttachableScripts",
    "Acacia.Editor.Inspection.Inspector.AttachScript",
    "Acacia.Editor.Inspection.Inspector.DetachScript",
    "Acacia.Editor.Inspection.Inspector.SetScriptEnabled",
    "Acacia.Editor.Inspection.Inspector.GetValue",
    "Acacia.Editor.Inspection.Inspector.SetValue",
    "Acacia.Editor.Inspection.Inspector.ArrayEdit",
    "Acacia.Editor.Inspection.Inspector.ResetComponent",
    "Acacia.Editor.Inspection.Inspector.RevertProperty",
    "Acacia.Editor.Inspection.Inspector.RevertAll",
    "Acacia.Editor.World.NodeAssets.Instantiate",
    "Acacia.Editor.World.NodeAssets.CreateNodeAsset",
    "Acacia.Editor.Inspection.InspectorEditorRegistry.Register",
    "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors",
    "Acacia.Editor.World.WorldInspector.SetComponentField",
    "Acacia.Editor.World.WorldInspector.SetScriptField",
    "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
    "Acacia.Editor.Diagnostics.EditorConsole.Clear",
    "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
    "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled",
    "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay",
    "Acacia.Editor.Diagnostics.EditorConsole.Execute",
    "Acacia.Editor.Diagnostics.EditorConsole.GetCommands",
    "Acacia.Editor.Service.Jobs.EnqueueImportAsset",
    "Acacia.Editor.Service.Jobs.RunNext",
    "Acacia.Editor.Service.Jobs.Run",
    "Acacia.Editor.Service.Jobs.List",
];

pub(in crate::host) fn route_descriptor_value(route: &str) -> Option<EditorHostValue> {
    DESCRIPTOR_PROVIDERS
        .iter()
        .find_map(|descriptor| descriptor(route))
}

pub(in crate::host) fn route_descriptor(
    route: &str,
    kind: &'static str,
    description: &'static str,
    arguments: Vec<EditorHostValue>,
    returns: &'static str,
    notes: Vec<&'static str>,
) -> EditorHostValue {
    let expects_result = kind != "command";
    object([
        ("api", route.to_string().into()),
        ("routeId", route.to_string().into()),
        ("protocolVersion", EDITOR_PROTOCOL_VERSION.into()),
        ("schemaVersion", EDITOR_ROUTE_SCHEMA_VERSION.into()),
        ("kind", kind.into()),
        ("description", description.into()),
        (
            "lifecycle",
            object([
                ("stability", "stable".into()),
                ("since", "0.1.0".into()),
                ("deprecated", false.into()),
                ("replacedBy", EditorHostValue::Null),
            ]),
        ),
        (
            "request",
            object([
                ("api", route.to_string().into()),
                ("expectsResult", expects_result.into()),
                ("arguments", EditorHostValue::List(arguments)),
            ]),
        ),
        (
            "response",
            object([
                ("value", returns.into()),
                (
                    "error",
                    "null on success; otherwise object { kind: string, message: string }".into(),
                ),
                ("message", "string command/status message".into()),
                ("refreshHints", "list<string>".into()),
            ]),
        ),
        (
            "notes",
            EditorHostValue::List(
                notes
                    .into_iter()
                    .map(|note| note.to_string().into())
                    .collect(),
            ),
        ),
    ])
}

pub(in crate::host) fn validate_route_descriptor_contract(
    descriptors: &[EditorHostValue],
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut route_ids = BTreeMap::<String, usize>::new();

    for (index, descriptor) in descriptors.iter().enumerate() {
        let Some(fields) = host_object_fields(descriptor) else {
            errors.push(format!("descriptor {index} is not an object"));
            continue;
        };

        let api = match host_string_field(fields, "api") {
            Some(api) if !api.is_empty() => api,
            _ => {
                errors.push(format!("descriptor {index} is missing api"));
                ""
            }
        };
        let route_id = match host_string_field(fields, "routeId") {
            Some(route_id) if !route_id.is_empty() => {
                *route_ids.entry(route_id.to_string()).or_insert(0) += 1;
                route_id
            }
            _ => {
                errors.push(format!("descriptor {index} is missing routeId"));
                ""
            }
        };
        if !api.is_empty() && !route_id.is_empty() && route_id != api {
            errors.push(format!(
                "descriptor {index} routeId {route_id:?} does not match api {api:?}"
            ));
        }

        match host_string_field(fields, "protocolVersion") {
            Some(EDITOR_PROTOCOL_VERSION) => {}
            Some(version) => errors.push(format!(
                "descriptor {index} protocolVersion {version:?} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} is missing protocolVersion")),
        }
        match host_u64_field(fields, "schemaVersion") {
            Some(EDITOR_ROUTE_SCHEMA_VERSION) => {}
            Some(version) => errors.push(format!(
                "descriptor {index} schemaVersion {version} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} is missing schemaVersion")),
        }

        let Some(lifecycle) = fields.get("lifecycle").and_then(host_object_fields) else {
            errors.push(format!("descriptor {index} is missing lifecycle"));
            continue;
        };
        match host_string_field(lifecycle, "stability") {
            Some("stable" | "experimental" | "deprecated") => {}
            Some(stability) => errors.push(format!(
                "descriptor {index} lifecycle stability {stability:?} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} lifecycle is missing stability")),
        }
        if host_string_field(lifecycle, "since").is_none() {
            errors.push(format!("descriptor {index} lifecycle is missing since"));
        }
        if host_bool_field(lifecycle, "deprecated").is_none() {
            errors.push(format!(
                "descriptor {index} lifecycle is missing deprecated"
            ));
        }
        if !lifecycle.contains_key("replacedBy") {
            errors.push(format!(
                "descriptor {index} lifecycle is missing replacedBy"
            ));
        }
    }

    for (route_id, count) in route_ids {
        if count > 1 {
            errors.push(format!(
                "duplicate routeId {route_id:?} appears {count} times"
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn host_object_fields(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

fn host_string_field<'a>(
    fields: &'a BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<&'a str> {
    fields.get(name).and_then(EditorHostValue::as_str)
}

fn host_u64_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<u64> {
    fields.get(name).and_then(EditorHostValue::as_u64)
}

fn host_bool_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<bool> {
    fields.get(name).and_then(EditorHostValue::as_bool)
}

fn route_arg(
    name: &'static str,
    ty: &'static str,
    required: bool,
    description: &'static str,
) -> EditorHostValue {
    object([
        ("name", name.into()),
        ("type", ty.into()),
        ("required", required.into()),
        ("description", description.into()),
    ])
}
