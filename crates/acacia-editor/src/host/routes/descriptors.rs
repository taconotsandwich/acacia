use std::collections::BTreeMap;

use super::super::{object, EditorHostValue, EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION};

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
    let descriptor = match route {
        "Acacia.Editor.Headless.Snapshot" => route_descriptor(
            route,
            "query",
            "Return one compact editor state snapshot for agent synchronization.",
            Vec::new(),
            "object HeadlessSnapshot",
            vec!["Use this after mutating commands to re-sync project, world, asset, selection, console, dirty, and undo state."],
        ),
        "Acacia.Editor.Headless.DescribeRoute" => route_descriptor(
            route,
            "query",
            "Describe one headless editor route, including argument schema and return shape.",
            vec![route_arg("route", "string", true, "Route API id to describe.")],
            "object RouteDescriptor",
            Vec::new(),
        ),
        "Acacia.Editor.Headless.DescribeRoutes" => route_descriptor(
            route,
            "query",
            "Return descriptors for every Rust-backed headless editor route.",
            Vec::new(),
            "list<RouteDescriptor>",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.Session" => route_descriptor(
            route,
            "query",
            "Return the current editor session/project summary.",
            Vec::new(),
            "object { projectPath, projectName, engineVersion, isDirty, playModeState }",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.PlayModeState" => route_descriptor(
            route,
            "query",
            "Return the current play mode state.",
            Vec::new(),
            "string: Edit | Playing | Paused",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.EnterPlayMode" => route_descriptor(
            route,
            "command",
            "Enter play mode for the editor session.",
            Vec::new(),
            "command result",
            vec!["With a runtime backend installed this loads the current world document into a live headless world and runs entry lifecycle; otherwise it only records the play-mode state transition."],
        ),
        "Acacia.Editor.EditorApplication.PausePlayMode" => route_descriptor(
            route,
            "command",
            "Pause play mode.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.StepFrame" => route_descriptor(
            route,
            "command",
            "Advance play mode by one or more deterministic frames.",
            vec![route_arg(
                "frames",
                "u64",
                false,
                "Number of fixed-step frames to advance (default 1). Only used when a runtime backend is installed.",
            )],
            "command result",
            vec!["With a runtime backend installed this ticks the live world; otherwise it only records a state transition."],
        ),
        "Acacia.Editor.EditorApplication.ExitPlayMode" => route_descriptor(
            route,
            "command",
            "Exit play mode and return to edit state.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.PlayStateSnapshot" => route_descriptor(
            route,
            "query",
            "Serialize the live play-mode world back to a node-file tree so an agent can read component values the simulation produced. Requires a runtime backend and an active play session.",
            Vec::new(),
            "object: serialized NodeFile { node_file, node: [..] }",
            vec!["Errors when no runtime backend is installed or no play session is active."],
        ),
        "Acacia.Editor.EditorApplication.SendCommand" => route_descriptor(
            route,
            "command",
            "Inject a string command into a live play session by writing a running script's public string field. The headless 'input' channel for command-driven games (e.g. feeding a chess move): the script reads the value on the next StepFrame. Requires a runtime backend and an active scripted play session.",
            vec![
                route_arg(
                    "script",
                    "string",
                    true,
                    "Script class name as it appears in the node scripts table (e.g. \"ChessGame\").",
                ),
                route_arg(
                    "field",
                    "string",
                    false,
                    "Public string field on the script to write (default \"Command\").",
                ),
                route_arg(
                    "value",
                    "string",
                    true,
                    "The command value delivered to the script (e.g. a UCI move \"e2e4\").",
                ),
            ],
            "command result",
            vec!["Errors when no backend/active session, or the script/field is unknown."],
        ),
        "Acacia.Editor.EditorApplication.SendInput" => route_descriptor(
            route,
            "command",
            "Drive the live play session's keyboard for the next frame — the headless 'input' channel for real-time, input-driven games. The backend feeds raw device state so a running script reads it through the normal Keyboard API (Keyboard.Current.IsPressed) on the next StepFrame; the agent is the player. State persists until the next call: hold a key by repeating it each step, release it by omitting it. Requires a runtime backend and an active scripted play session.",
            vec![route_arg(
                "keys",
                "list<string>",
                false,
                "Control names held this frame, e.g. [\"ArrowLeft\", \"Space\"] (matching the engine's Key enum). Empty or omitted releases all keys.",
            )],
            "command result",
            vec!["Errors when no backend or no active session accepts input."],
        ),
        "Acacia.Editor.EditorApplication.SendPointer" => route_descriptor(
            route,
            "command",
            "Drive the live play session's mouse for the next frame — the pointer counterpart to SendInput. Sets the cursor position and the held buttons so a running script reads them through the mouse control paths (Mouse/Position, Mouse/LeftButton) on the next StepFrame. State persists until the next call. Requires a runtime backend and an active scripted play session.",
            vec![
                route_arg("x", "number", true, "Cursor x position (viewport pixels)."),
                route_arg("y", "number", true, "Cursor y position (viewport pixels)."),
                route_arg(
                    "buttons",
                    "list<string>",
                    false,
                    "Buttons held this frame under Mouse/, e.g. [\"LeftButton\"]. Empty or omitted releases all buttons.",
                ),
            ],
            "command result",
            vec!["Errors when no backend or no active session accepts input."],
        ),
        "Acacia.Editor.EditorApplication.RenderFrame" => route_descriptor(
            route,
            "command",
            "Render the current world document to an image file offscreen (a headless screenshot) so an agent can see what it is building without a window. Requires a runtime backend with a GPU adapter; the active camera drives the view and clear color.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Output image file to write (PNG, by extension).",
                ),
                route_arg(
                    "width",
                    "u64",
                    false,
                    "Image width in pixels (default 640).",
                ),
                route_arg(
                    "height",
                    "u64",
                    false,
                    "Image height in pixels (default 360).",
                ),
            ],
            "object: { path, width, height, nonBlank, meanLuma }",
            vec!["Errors when no runtime backend is installed or no GPU adapter is available."],
        ),
        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        "Acacia.Editor.Authoring.Navigation.Bake" => route_descriptor(
            route,
            "query",
            "Bake a navmesh from triangle geometry and return the resulting mesh's polygon/vertex counts and bounds. A CPU bake that needs no active play session; requires a runtime backend with navigation support.",
            vec![
                route_arg(
                    "vertices",
                    "list<f64>",
                    true,
                    "Flat vertex positions as x, y, z triples (length divisible by 3).",
                ),
                route_arg(
                    "indices",
                    "list<u64>",
                    true,
                    "Triangle indices into vertices (3 per triangle).",
                ),
                route_arg("cellSize", "f64", false, "Horizontal voxel size (default 0.3)."),
                route_arg("cellHeight", "f64", false, "Vertical voxel size (default 0.2)."),
                route_arg("agentRadius", "f64", false, "Agent radius (default 0.5)."),
                route_arg("agentHeight", "f64", false, "Agent height (default 2.0)."),
                route_arg("agentStepHeight", "f64", false, "Max step height (default 0.4)."),
                route_arg(
                    "agentMaxSlopeDegrees",
                    "f64",
                    false,
                    "Max walkable slope in degrees (default 45).",
                ),
                route_arg(
                    "twoSided",
                    "bool",
                    false,
                    "Treat both face windings as walkable (default false; set when input winding is inconsistent).",
                ),
            ],
            "object: { polygonCount, vertexCount, boundsMin, boundsMax }",
            vec!["Errors on malformed geometry (lengths not multiples of 3, out-of-range index) or when no navigation-capable runtime backend is installed."],
        ),
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Authoring.Lighting.BakeProbes" => route_descriptor(
            route,
            "query",
            "Bake diffuse light-probe irradiance from analytic lights: for each probe position, sum an ambient term, every directional light, and every point light (inverse-square with a smooth range cutoff). A CPU bake that needs no play session, render device or window.",
            vec![
                route_arg(
                    "probes",
                    "list<[f64;3]>",
                    true,
                    "Probe positions to bake, each a [x, y, z] world-space point.",
                ),
                route_arg(
                    "ambient",
                    "[f64;3]",
                    false,
                    "Constant ambient irradiance [r, g, b] added to every probe (default [0,0,0]).",
                ),
                route_arg(
                    "directionalLights",
                    "list<object>",
                    false,
                    "Directional lights, each { color: [r,g,b], intensity }.",
                ),
                route_arg(
                    "pointLights",
                    "list<object>",
                    false,
                    "Point lights, each { position: [x,y,z], color: [r,g,b], intensity, range }.",
                ),
            ],
            "list of { position: [x,y,z], irradiance: [r,g,b] }",
            vec!["Errors when 'probes' is missing or an entry is not a 3-number list."],
        ),
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.ShaderGraph.Compile" => route_descriptor(
            route,
            "query",
            "Compile a shader node graph to a WGSL fragment shader. Each node evaluates to a vec4; the graph is the data model behind a visual shader editor and this is its codegen. Returns the generated WGSL source.",
            vec![
                route_arg(
                    "nodes",
                    "list<object>",
                    true,
                    "Graph nodes, each { id: u32, kind, ... }. kinds: 'color' {value:[r,g,b,a]}, 'scalar' {value}, 'uv', 'add'/'multiply' {a,b}, 'mix' {a,b,t} (a/b/t are node ids).",
                ),
                route_arg("output", "u32", true, "Id of the node whose value the shader returns."),
            ],
            "string: the generated WGSL fragment shader",
            vec!["Errors on an unknown node kind, a missing referenced node, a cycle, or no output node."],
        ),
        "Acacia.Editor.EditorApplication.SaveCurrentWorld"
        | "Acacia.Editor.EditorApplication.SaveAll" => route_descriptor(
            route,
            "command",
            "Save the current world document.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldDocument.Current" => route_descriptor(
            route,
            "query",
            "Return the active world document, or null when no world document is loaded.",
            Vec::new(),
            "object WorldDocument { id, path, name } | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldDocument.New" => route_descriptor(
            route,
            "command+value",
            "Create a new empty world document as the active document. Held in memory until saved.",
            vec![route_arg(
                "path",
                "string",
                false,
                "Project-relative path for the new world document.",
            )],
            "object WorldDocument { id, path, name }",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldDocument.Open" => route_descriptor(
            route,
            "command+value",
            "Open a project-relative world document as the active document.",
            vec![route_arg(
                "path",
                "string",
                true,
                "Project-relative path to the .acacia world file to load.",
            )],
            "object WorldDocument { id, path, name }",
            vec!["Errors if no project is open, or the path escapes the project or does not exist."],
        ),
        "Acacia.Editor.World.WorldDocument.Save" => route_descriptor(
            route,
            "command",
            "Save the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "command result",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.SaveAs" => route_descriptor(
            route,
            "command",
            "Repoint the addressed active world document at a new project-relative path and save it there.",
            vec![
                route_arg(
                    "id",
                    "string",
                    true,
                    "World document id. Must match the active document path.",
                ),
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative destination path for the world document.",
                ),
            ],
            "command result",
            vec!["Errors when no world document is loaded, the id is not active, or the path escapes the project."],
        ),
        "Acacia.Editor.World.WorldDocument.Close" => route_descriptor(
            route,
            "command",
            "Close the addressed active world document and clear the loaded world.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "command result",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.Path" => route_descriptor(
            route,
            "query",
            "Return the project-relative path for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "string",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.Name" => route_descriptor(
            route,
            "query",
            "Return the display name for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "string",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.IsDirty" => route_descriptor(
            route,
            "query",
            "Return whether the addressed active world document has unsaved authored-node changes.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "bool",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.Roots" => route_descriptor(
            route,
            "query",
            "Return root node ids for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "list<string>",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.EditorApplication.RepaintAll" => route_descriptor(
            route,
            "command",
            "Record a repaint request.",
            Vec::new(),
            "no-op command result",
            Vec::new(),
        ),
        "Acacia.Editor.Build.BuildScripts" => route_descriptor(
            route,
            "command",
            "Compile the project's C# scripts with `dotnet build`.",
            Vec::new(),
            "command result",
            vec!["On failure the command message carries the dotnet stdout/stderr so an agent can act on compile diagnostics. Requires the dotnet toolchain."],
        ),
        "Acacia.Editor.Scripting.ScriptReloadState" => route_descriptor(
            route,
            "query",
            "Return the editor script reload lifecycle state, active play-mode script-change policy, and reload lock status.",
            Vec::new(),
            "object: { state, policy, locked }",
            Vec::new(),
        ),
        "Acacia.Editor.Scripting.SetScriptChangePolicy" => route_descriptor(
            route,
            "command+value",
            "Set how Build Scripts completion behaves while play mode has managed scripts loaded.",
            vec![route_arg(
                "policy",
                "string",
                true,
                "ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload.",
            )],
            "object: { policy, state }",
            Vec::new(),
        ),
        "Acacia.Editor.Scripting.ReloadScripts" => route_descriptor(
            route,
            "command+value",
            "Reload managed scripts inside the active play session using the current built assembly.",
            Vec::new(),
            "object: { mode, message }",
            vec!["Errors when no managed play session is active, reload is locked, or reload/reattach fails."],
        ),
        "Acacia.Editor.Scripting.LockScriptReload" => route_descriptor(
            route,
            "command+value",
            "Lock script reload during an unsafe editor interaction. Build Scripts completion leaves reload pending while locked.",
            Vec::new(),
            "object: { locked }",
            Vec::new(),
        ),
        "Acacia.Editor.Scripting.UnlockScriptReload" => route_descriptor(
            route,
            "command+value",
            "Release one script reload lock acquired by LockScriptReload.",
            Vec::new(),
            "object: { locked }",
            Vec::new(),
        ),
        "Acacia.Editor.Build.BuildPlayer" => route_descriptor(
            route,
            "command",
            "Build a runnable player (game) for the open project by running the `acacia build` pipeline (import assets, pack nodes, generate catalog, compile C# + runtime, link, bundle). Returns the build output directory.",
            vec![
                route_arg(
                    "profile",
                    "string",
                    false,
                    "Build profile: 'dev' (default) or 'release'.",
                ),
                route_arg(
                    "target",
                    "string",
                    false,
                    "Target platform (e.g. linux, windows, web); defaults to the host platform.",
                ),
                route_arg(
                    "headless",
                    "bool",
                    false,
                    "Build a headless / server target (default false).",
                ),
            ],
            "command result; value is the build output summary (the output directory)",
            vec!["Long-running: invokes the cargo + dotnet toolchains as a subprocess. On failure the message carries the build output so an agent can diagnose. Requires the cargo and dotnet toolchains."],
        ),
        "Acacia.Editor.Build.CreateScript" => route_descriptor(
            route,
            "command",
            "Create a new C# script asset (AcaciaScript subclass) from the project template.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Script class name (a valid C# identifier; the `.cs` file is created under assets/scripts).",
            )],
            "command result",
            vec!["The created script must be compiled with BuildScripts before it can be attached."],
        ),
        "Acacia.Editor.Packages.EnginePackages.GetPackages" => route_descriptor(
            route,
            "query",
            "Return the engine package catalog and the open project's requested/resolved package state.",
            Vec::new(),
            "object { requested: list<string>, enabled: list<string>, packages: list<EnginePackage> }",
            vec!["`engine` is required and appears only in the resolved enabled list, never in requested."],
        ),
        "Acacia.Editor.Packages.EnginePackages.SetEnabled" => route_descriptor(
            route,
            "command+value",
            "Replace the open project's requested optional engine packages.",
            vec![route_arg(
                "enabled",
                "list<string>",
                true,
                "Requested optional package IDs. Do not include the required `engine` package.",
            )],
            "object { requested: list<string>, enabled: list<string> }",
            vec!["Validates IDs and dependency closure through the shared engine package catalog before writing acacia.toml."],
        ),
        "Acacia.Editor.Launcher.Launcher.RecentProjects" => route_descriptor(
            route,
            "query",
            "List recent projects known to the launcher service.",
            Vec::new(),
            "list<LauncherProjectInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.Settings" => route_descriptor(
            route,
            "query",
            "Return launcher defaults such as project directory and theme.",
            Vec::new(),
            "object LauncherSettings",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.ValidateProjectPath" => route_descriptor(
            route,
            "query",
            "Validate whether a filesystem path points at an Acacia project.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectStatus",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.OpenProject" => route_descriptor(
            route,
            "command",
            "Open a project in this headless editor host.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectInfo | null",
            vec!["The CLI --project option runs this route before the requested editor action."],
        ),
        "Acacia.Editor.Launcher.Launcher.CreateProject" => route_descriptor(
            route,
            "command+value",
            "Create a project and open it in this headless editor host.",
            vec![
                route_arg(
                    "path",
                    "string",
                    false,
                    "Full project directory path. Alternative to options.",
                ),
                route_arg(
                    "options",
                    "object { name: string, location: string }",
                    false,
                    "Project name and parent directory. Alternative to path.",
                ),
            ],
            "object LauncherProjectResult",
            vec!["Either path or options is required."],
        ),
        "Acacia.Editor.Launcher.Launcher.RegisterExistingProject" => route_descriptor(
            route,
            "command+value",
            "Add an existing project to the launcher recents list.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectInfo | null",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.RemoveRecentProject" => route_descriptor(
            route,
            "command",
            "Remove a project path from launcher recents.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Import" => route_descriptor(
            route,
            "command+value",
            "Import one project asset and refresh editor asset state.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative asset path, with or without assets/ prefix.",
                ),
                route_arg("force", "bool", false, "Force import even if cache is fresh."),
                route_arg(
                    "importerId",
                    "string",
                    false,
                    "Specific importer id from AssetImporterRegistry.GetImporters.",
                ),
            ],
            "string AssetId | null",
            vec!["Returns the imported asset id when import succeeds and the asset can be resolved by path."],
        ),
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => route_descriptor(
            route,
            "command+value",
            "Generate a primitive mesh asset (no modeling tool needed) and import it as a loadable Mesh.",
            vec![
                route_arg(
                    "shape",
                    "string (cube | sphere | plane | capsule)",
                    true,
                    "Primitive shape to generate.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; the mesh is written to assets/meshes/<name>.mesh.",
                ),
            ],
            "string AssetId",
            vec!["Set MeshFilter3D.Mesh on a node to the returned id to render the primitive."],
        ),
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => route_descriptor(
            route,
            "command+value",
            "Create an unlit material asset and import it as a loadable Material.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/materials/<name>.acaciadata.",
                ),
                route_arg(
                    "baseColor",
                    "list<number>[4] (RGBA)",
                    false,
                    "Base color; defaults to white [1,1,1,1].",
                ),
            ],
            "string AssetId",
            vec!["Set MeshRenderer3D.Material on a node to the returned id."],
        ),
        "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => route_descriptor(
            route,
            "command+value",
            "Create a data asset for a harvested AcaciaData type and import it. The file is a flat TOML document with the type header and one zero-valued line per schema field. Returns the new asset id.",
            vec![
                route_arg(
                    "typeName",
                    "string",
                    true,
                    "Harvested data type's short or fully qualified name; must exist in the built data manifest.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/data/<name>.acaciadata.",
                ),
            ],
            "string AssetId",
            vec!["Errors if no schema is built, the type is unknown, or assets/data/<name>.acaciadata exists."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument" => route_descriptor(
            route,
            "command+value",
            "Create a UI document asset at assets/ui/<name>.html from a default template, and register it. Returns the project-relative path.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Asset file stem; written to assets/ui/<name>.html.",
            )],
            "string path",
            vec!["Errors if the name is invalid or assets/ui/<name>.html already exists."],
        ),
        #[cfg(feature = "editor-package-acacia-animation")]
        "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => route_descriptor(
            route,
            "command+value",
            "Create an empty animation-clip asset for the Timeline window at assets/animations/<name>.acaciadata and register it. The clip starts with no skeleton and no tracks. Returns the project-relative path.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/animations/<name>.acaciadata.",
                ),
                route_arg("duration", "f64", false, "Clip duration in seconds (default 1.0)."),
                route_arg("sampleRate", "f64", false, "Sample rate in Hz (default 30.0)."),
            ],
            "string path",
            vec!["Errors if the name is invalid or assets/animations/<name>.acaciadata already exists."],
        ),
        #[cfg(feature = "editor-package-acacia-timeline")]
        "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => route_descriptor(
            route,
            "command+value",
            "Create an empty timeline asset for the timeline editor at assets/timelines/<name>.acaciadata.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/timelines/<name>.acaciadata.",
                ),
                route_arg(
                    "duration",
                    "f64",
                    false,
                    "Timeline duration in seconds (default 5.0).",
                ),
            ],
            "string path",
            vec![
                "The created file is a typed data asset (type = \"Timeline\") with empty bindings, tracks, markers, and groups.",
                "The Timeline inspector exposes duration editing and read-only counts.",
            ],
        ),
        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => route_descriptor(
            route,
            "query",
            "List built-in asset importers and supported extensions.",
            Vec::new(),
            "list<AssetImporterDescriptor>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => route_descriptor(
            route,
            "command+value",
            "Register outputs produced by a managed importer.",
            vec![route_arg(
                "outputs",
                "list<object { asset: string AssetId, path: string, typeName: string }>",
                true,
                "Imported asset outputs to atomically register.",
            )],
            "string AssetId of first output",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Refresh" => route_descriptor(
            route,
            "command+value",
            "Refresh asset registry state from disk with explicit scan/import behavior.",
            vec![route_arg(
                "options",
                "object { mode: ScanOnly | ImportStale }",
                true,
                "ScanOnly updates registry and lifecycle state. ImportStale also reimports stale assets.",
            )],
            "object { assetCount: i64, staleCount: i64, importedCount: i64 }",
            vec!["The route rejects missing options and unknown modes."],
        ),
        "Acacia.Editor.Assets.EditorAssets.GetFolders" => route_descriptor(
            route,
            "query",
            "List immediate child folders below an asset folder.",
            vec![route_arg(
                "path",
                "string",
                true,
                "Asset folder path. Empty string means asset root.",
            )],
            "list<AssetFolderInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetAssets" => route_descriptor(
            route,
            "query",
            "List assets directly inside one asset folder.",
            vec![route_arg(
                "folder",
                "string",
                true,
                "Asset folder path. Empty string means asset root.",
            )],
            "list<AssetInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetAsset" => route_descriptor(
            route,
            "query",
            "Get one asset by id.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetInfo",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => route_descriptor(
            route,
            "query",
            "Get one asset by project-relative path.",
            vec![route_arg("path", "string", true, "Asset path.")],
            "object AssetInfo | null",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetPath" => route_descriptor(
            route,
            "query",
            "Resolve an asset id to its project-relative path.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "string",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Search" => route_descriptor(
            route,
            "query",
            "Search imported asset registry entries.",
            vec![route_arg(
                "query",
                "object { text?: string, folder?: string, typeName?: string, labels?: list<string> }",
                false,
                "Structured search query.",
            )],
            "object { totalCount: u64, assets: list<AssetInfo> }",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetPreview" => route_descriptor(
            route,
            "query",
            "Return preview metadata for one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetPreview",
            vec!["Image assets return source dimensions and a null texture until the managed texture bridge exists; non-image assets return zero dimensions and null texture."],
        ),
        "Acacia.Editor.Assets.EditorAssets.GetDependencies" => route_descriptor(
            route,
            "query",
            "Return direct dependencies and reverse dependents for one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetDependencyInfo",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Reimport" => route_descriptor(
            route,
            "command+value",
            "Reimport one registered asset by id.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "string AssetId",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Rename" => route_descriptor(
            route,
            "command",
            "Rename one registered asset file.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("newName", "string", true, "New filename."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Move" => route_descriptor(
            route,
            "command",
            "Move one registered asset to another asset folder.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("targetFolder", "string", true, "Destination asset folder."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Delete" => route_descriptor(
            route,
            "command",
            "Delete one registered asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.CreateFolder" => route_descriptor(
            route,
            "command",
            "Create an asset folder.",
            vec![
                route_arg("parent", "string", true, "Parent asset folder."),
                route_arg("name", "string", true, "New folder name."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.DeleteFolder" => route_descriptor(
            route,
            "command",
            "Delete an empty asset folder.",
            vec![route_arg("path", "string", true, "Asset folder path.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetLabels" => route_descriptor(
            route,
            "query",
            "Get labels assigned to one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "list<string>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.SetLabels" => route_descriptor(
            route,
            "command",
            "Replace labels assigned to one asset.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("labels", "list<string>", true, "Labels to assign."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.SetField" => route_descriptor(
            route,
            "command",
            "Edit one editable parameter of an asset (currently material sources).",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Field key (the inspector 'Material' row's field_key, equal to the TOML key).",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not an editable material, the field is unknown, or the value is invalid. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetElementField" => route_descriptor(
            route,
            "command",
            "Edit one field of a UIDocument element identified by its required data-acacia-id.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "element",
                    "string",
                    true,
                    "Stable element id from the data-acacia-id attribute.",
                ),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Element field: text, class, style, or attr:<name>.",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the element is missing, the field is unsupported, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStylesheetField" => route_descriptor(
            route,
            "command",
            "Edit one selector or declaration value in a project-local CSS file linked from a UIDocument.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "href",
                    "string",
                    true,
                    "Stylesheet href exactly as authored in the UIDocument link tag.",
                ),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>.",
                ),
                route_arg("value", "string", true, "Serialized selector or declaration value."),
            ],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, the href is not a project-local .css file, the stylesheet is missing, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the owning UIDocument asset."],
        ),
        "Acacia.Editor.Assets.CssAssets.SetStylesheetField" => route_descriptor(
            route,
            "command",
            "Edit one selector or declaration value in a standalone CSS asset.",
            vec![
                route_arg("asset", "string AssetId", true, "CSS asset id."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>.",
                ),
                route_arg("value", "string", true, "Serialized selector or declaration value."),
            ],
            "command result",
            vec!["Errors when the asset is not a standalone .css asset, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the CSS asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStyleProperty" => route_descriptor(
            route,
            "command",
            "Set one CSS property for a UIDocument element identified by its required data-acacia-id.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "element",
                    "string",
                    true,
                    "Stable element id from the data-acacia-id attribute.",
                ),
                route_arg(
                    "property",
                    "string",
                    true,
                    "CSS property name, for example width or background-color.",
                ),
                route_arg("value", "string", true, "Serialized CSS value."),
            ],
            "command result",
            vec!["Resolves the element's active declaration and edits that source: inline style, embedded <style>, or linked project-local .css. If the property is missing, creates an explicit #id rule in the last editable stylesheet source. Errors when the element is missing, the property/value is invalid, or the element lacks an id needed for a new explicit rule. Journaled for undo/redo and reimports the owning UIDocument asset."],
        ),
        "Acacia.Editor.Assets.NodeAssets.SetNodeField" => route_descriptor(
            route,
            "command",
            "Edit one local node field inside a Node asset source file.",
            vec![
                route_arg("asset", "string AssetId", true, "Node asset id."),
                route_arg("node", "string NodeId", true, "Local node id inside the asset."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Node field: name, active, or order.",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not a Node asset source, the node is missing, the field is unsupported, or the value is invalid. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => route_descriptor(
            route,
            "command+value",
            "Insert one authored HTML/CSS UI element template into a UIDocument. The inserted element receives an explicit data-acacia-id and the matching CSS class/style block.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "parent",
                    "string",
                    false,
                    "Parent data-acacia-id. Empty or omitted inserts under <body>.",
                ),
                route_arg(
                    "template",
                    "string",
                    true,
                    "Template key: panel, label, button, image, or video.",
                ),
            ],
            "string inserted data-acacia-id",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the parent element is missing, the template key is unknown, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => route_descriptor(
            route,
            "command",
            "Explicitly rewrite an imported UIDocument source to add stable data-acacia-id attributes for strict hierarchy authoring.",
            vec![route_arg("asset", "string AssetId", true, "UIDocument asset id.")],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, existing data-acacia-id values are duplicated, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),
        "Acacia.Editor.Assets.EditorAssets.StartAssetEditing"
        | "Acacia.Editor.Assets.EditorAssets.StopAssetEditing" => route_descriptor(
            route,
            "command",
            "Record an asset-editing batch boundary.",
            Vec::new(),
            "no-op command result",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.CanUndo" => route_descriptor(
            route,
            "query",
            "Return whether undo is available.",
            Vec::new(),
            "bool",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.CanRedo" => route_descriptor(
            route,
            "query",
            "Return whether redo is available.",
            Vec::new(),
            "bool",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.NextUndoLabel" => route_descriptor(
            route,
            "query",
            "Return the next undo command label.",
            Vec::new(),
            "string | null",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.NextRedoLabel" => route_descriptor(
            route,
            "query",
            "Return the next redo command label.",
            Vec::new(),
            "string | null",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.Undo" => route_descriptor(
            route,
            "command",
            "Run one undo operation.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.Redo" => route_descriptor(
            route,
            "command",
            "Run one redo operation.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.Selection.Nodes" => route_descriptor(
            route,
            "query",
            "Return selected world nodes.",
            Vec::new(),
            "list<string NodeId>",
            Vec::new(),
        ),
        "Acacia.Editor.World.Selection.Active" => route_descriptor(
            route,
            "query",
            "Return the active selected world node.",
            Vec::new(),
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.Selection.Set" => route_descriptor(
            route,
            "command",
            "Set world-node selection.",
            vec![
                route_arg("node", "string NodeId", false, "Node to select."),
                route_arg(
                    "nodes",
                    "list<string NodeId>",
                    false,
                    "Node list; first item becomes active.",
                ),
            ],
            "command result",
            vec!["Either node or nodes is required. Empty input is treated as success/no-op."],
        ),
        "Acacia.Editor.World.Selection.Clear" => route_descriptor(
            route,
            "command",
            "Clear world-node selection.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetRootNodes" => route_descriptor(
            route,
            "query",
            "List root world nodes.",
            Vec::new(),
            "list<WorldNodeInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetChildren" => route_descriptor(
            route,
            "query",
            "List direct children for a world node.",
            vec![route_arg("node", "string NodeId", true, "Parent node id.")],
            "list<WorldNodeInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetNode" => route_descriptor(
            route,
            "query",
            "Get one world node by id.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object WorldNodeInfo",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Rename" => route_descriptor(
            route,
            "command",
            "Rename a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("name", "string", true, "New node name."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.CreateNode" => route_descriptor(
            route,
            "command+value",
            "Create a world node.",
            vec![route_arg(
                "options",
                "object { name?: string, parent?: string NodeId, transform?: EditorTransform, \
                 dimension: \"general\" | \"2d\" | \"3d\" }",
                true,
                "Structured create options. Omit 'parent' (or pass null) to create at the top \
                 level of the open node file; pass a node id to create under it (placement is \
                 deterministic and never depends on the current selection). 'dimension' is \
                 required and pins the new node's kind. \
                 A general node has no transform, so combining dimension='general' with a \
                 transform is an error.",
            )],
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Duplicate" => route_descriptor(
            route,
            "command+value",
            "Duplicate a world node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Delete" => route_descriptor(
            route,
            "command",
            "Delete a world node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Reparent" => route_descriptor(
            route,
            "command",
            "Move a world node under a new parent or to root.",
            vec![
                route_arg("node", "string NodeId", true, "Child node id."),
                route_arg("newParent", "string NodeId | omitted", false, "New parent node id. Omit to move to root."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Reorder" => route_descriptor(
            route,
            "command",
            "Set a world node sibling index.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("siblingIndex", "i32", true, "New sibling index."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.SetEnabled" => route_descriptor(
            route,
            "command",
            "Set world node enabled state.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("enabled", "bool", true, "New enabled state."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetTransform2D" => route_descriptor(
            route,
            "query",
            "Get a 2D world node transform.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object EditorTransform2D { position: vec2, rotation: f32, scale: vec2 }",
            vec![
                "Strictly 2D. A 3D node must use GetTransform3D. A general node has no transform \
                 of any kind and is a State error.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.SetTransform2D" => route_descriptor(
            route,
            "command",
            "Set a 2D world node transform.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "transform",
                    "object { position: vec2, rotation: f32, scale: vec2 }",
                    true,
                    "Structured transform. All fields are required.",
                ),
            ],
            "command result",
            vec![
                "Strictly 2D. A 3D node must use SetTransform3D. A general node has no transform \
                 of any kind and is a State error that writes nothing.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.GetTransform3D" => route_descriptor(
            route,
            "query",
            "Get a 3D world node transform.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object EditorTransform { position: vec3, rotation: quat, scale: vec3 }",
            vec![
                "Strictly 3D. A 2D node must use GetTransform2D. A general node has no transform \
                 of any kind and is a State error.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.SetTransform3D" => route_descriptor(
            route,
            "command",
            "Set a 3D world node transform.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "transform",
                    "object { position: vec3, rotation: quat, scale: vec3 }",
                    true,
                    "Structured transform. All fields are required.",
                ),
            ],
            "command result",
            vec![
                "Strictly 3D. A 2D node must use SetTransform2D. A general node has no transform \
                 of any kind and is a State error that writes nothing.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.FindByName" => route_descriptor(
            route,
            "query",
            "Find the first world node with a name.",
            vec![route_arg("name", "string", true, "Node name.")],
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.Inspect" => route_descriptor(
            route,
            "query",
            "Return inspector context for one or more world nodes.",
            vec![
                route_arg("node", "string NodeId", false, "Single target node."),
                route_arg("nodes", "list<string NodeId>", false, "Multiple target nodes."),
            ],
            // The `scripts` entry carries each attached script's descriptor-driven
            // field model (`manifestKnown` plus a `properties` list of
            // {schema, value}) alongside the raw `fields` table, so an agent reads
            // back the same typed fields the inspector renders.
            "object InspectorContext",
            vec!["Either node or nodes is required."],
        ),
        "Acacia.Editor.Inspection.Inspector.GetComponentSchemas" => route_descriptor(
            route,
            "query",
            "List schemas for components attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<ComponentSchema>",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.GetAttachableComponents" => route_descriptor(
            route,
            "query",
            "List authoring components that may be attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<ComponentSchema>",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.AttachComponent" => route_descriptor(
            route,
            "command",
            "Attach a component to one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.RemoveComponent" => route_descriptor(
            route,
            "command",
            "Remove a component from one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.GetAttachableScripts" => route_descriptor(
            route,
            "query",
            "List compiled C# script types that may be attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<string>",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.AttachScript" => route_descriptor(
            route,
            "command",
            "Attach a compiled C# script (AcaciaScript subclass) to one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Compiled script full name or unambiguous short name; resolved against behavior_manifest.json.",
                ),
            ],
            "command result",
            vec!["The runtime instantiates and ticks the script on play; the script must be compiled (BuildScripts) to run."],
        ),
        "Acacia.Editor.Inspection.Inspector.DetachScript" => route_descriptor(
            route,
            "command",
            "Detach a C# script from one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Attached script key or a fully-qualified name whose short form matches.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.SetScriptEnabled" => route_descriptor(
            route,
            "command",
            "Enable or disable an attached C# script on one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Attached script key or a fully-qualified name whose short form matches.",
                ),
                route_arg(
                    "enabled",
                    "bool",
                    true,
                    "Whether the script should instantiate during play.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.GetValue" => route_descriptor(
            route,
            "query",
            "Read a typed inspector property value.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg(
                    "path",
                    "string | object { value: string }",
                    true,
                    "Property path.",
                ),
            ],
            "object PropertyValue",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.SetValue" => route_descriptor(
            route,
            "command",
            "Write a typed inspector property value.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg(
                    "path",
                    "string | object { value: string }",
                    true,
                    "Property path.",
                ),
                route_arg(
                    "value",
                    "string | bool | number | object PropertyValue",
                    true,
                    "New property value.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.ArrayEdit" => route_descriptor(
            route,
            "command",
            "Insert, remove, or reorder an element of an array field on a node's component. The path addresses the array (e.g. `waypoints` or `groups[0].items`); inserts append a default-valued element typed from the array's element type.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg("path", "string", true, "Path to the array field."),
                route_arg("op", "string", true, "One of 'insert', 'remove', 'move'."),
                route_arg("index", "u64", false, "Element index for 'remove'."),
                route_arg("from", "u64", false, "Source index for 'move'."),
                route_arg("to", "u64", false, "Destination index for 'move'."),
            ],
            "command result",
            vec!["Errors when the path does not point to an array, an index is out of bounds, or the node is a node instance."],
        ),
        "Acacia.Editor.Inspection.Inspector.ResetComponent" => route_descriptor(
            route,
            "command",
            "Reset one component to descriptor defaults.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.RevertProperty" => route_descriptor(
            route,
            "command",
            "Revert one overridden node instance property to the node-asset baseline.",
            vec![
                route_arg("node", "string NodeId", true, "Node id (instance root or descendant)."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg("path", "string", true, "Field name."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.RevertAll" => route_descriptor(
            route,
            "command",
            "Revert all overrides on the node instance owning the node.",
            vec![route_arg(
                "node",
                "string NodeId",
                true,
                "Node id (instance root or descendant).",
            )],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.NodeAssets.Instantiate" => route_descriptor(
            route,
            "command",
            "Instantiate a node asset as a new world node.",
            vec![
                route_arg("nodeAssetPath", "string", true, "Node asset source path."),
                route_arg(
                    "parent",
                    "string NodeId",
                    false,
                    "Omit (or pass null) to create at the top level of the open node file; pass a \
                     node id to create under it. Placement is deterministic and never depends on \
                     the current selection.",
                ),
            ],
            "string NodeId",
            Vec::new(),
        ),
        "Acacia.Editor.World.NodeAssets.CreateNodeAsset" => route_descriptor(
            route,
            "command",
            "Save the subtree rooted at a node as a reusable node asset under assets/node-assets/.",
            vec![
                route_arg("node", "string NodeId", true, "The node whose subtree becomes the node asset root."),
                route_arg("name", "string", true, "Node asset name (a single path segment, no extension)."),
            ],
            "command result; value is the new node asset's project-relative path",
            vec!["Errors if the node is unknown, the name is invalid, or assets/node-assets/<name>.acacia already exists."],
        ),
        "Acacia.Editor.Inspection.InspectorEditorRegistry.Register" => route_descriptor(
            route,
            "command",
            "Register an inspector editor descriptor.",
            vec![route_arg(
                "descriptor",
                "object { id: string, componentType: string|object, displayName?: string, priority?: i64 }",
                true,
                "Inspector editor descriptor.",
            )],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors" => {
            route_descriptor(
                route,
                "query",
                "List registered inspector editor descriptors.",
                Vec::new(),
                "list<InspectorEditorDescriptor>",
                Vec::new(),
            )
        }
        "Acacia.Editor.World.WorldInspector.SetComponentField" => route_descriptor(
            route,
            "command",
            "Set a raw component field string on a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("componentType", "string", true, "Component type."),
                route_arg("field", "string", true, "Field name."),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldInspector.SetScriptField" => route_descriptor(
            route,
            "command",
            "Set a raw script field string on a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("scriptName", "string", true, "Script name."),
                route_arg("field", "string", true, "Field name."),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" => route_descriptor(
            route,
            "query",
            "Read editor console entries.",
            vec![route_arg(
                "filter",
                "object { minimumLevel?: string, search?: string, category?: string, includeCollapsed?: bool }",
                false,
                "Console entry filter.",
            )],
            "list<ConsoleLogEntry>",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.Clear" => route_descriptor(
            route,
            "command",
            "Clear editor console entries.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled" => route_descriptor(
            route,
            "command",
            "Set whether PlayMode pauses when the runtime logs an error.",
            vec![route_arg("enabled", "bool", true, "Error-pause enabled state.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled" => route_descriptor(
            route,
            "command",
            "Set whether console duplicate collapse is enabled.",
            vec![route_arg("enabled", "bool", true, "Collapse enabled state.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay" => route_descriptor(
            route,
            "command",
            "Set whether the console clears when entering play mode.",
            vec![route_arg("enabled", "bool", true, "Clear-on-play state.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.Execute" => route_descriptor(
            route,
            "command+value",
            "Execute an editor console command line.",
            vec![route_arg(
                "commandLine",
                "string",
                true,
                "Console command line.",
            )],
            "object ConsoleCommandResult",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.GetCommands" => route_descriptor(
            route,
            "query",
            "List available editor console commands.",
            Vec::new(),
            "list<ConsoleCommand>",
            Vec::new(),
        ),
        "Acacia.Editor.Service.Jobs.EnqueueImportAsset" => route_descriptor(
            route,
            "command+value",
            "Create an import-asset job without running it.",
            vec![
                route_arg("path", "string", true, "Project-relative asset path."),
                route_arg("label", "string", false, "Optional job label."),
            ],
            "u64 EditorJobId",
            vec!["Call Acacia.Editor.Service.Jobs.Run with the returned id, or RunNext to run the oldest queued job."],
        ),
        "Acacia.Editor.Service.Jobs.RunNext" => route_descriptor(
            route,
            "command",
            "Run the next queued editor service job.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Service.Jobs.Run" => route_descriptor(
            route,
            "command",
            "Run a specific editor service job.",
            vec![route_arg("id", "u64", true, "Editor job id.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Service.Jobs.List" => route_descriptor(
            route,
            "query",
            "List queued/completed editor service jobs.",
            Vec::new(),
            "list<EditorJobSnapshot>",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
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
