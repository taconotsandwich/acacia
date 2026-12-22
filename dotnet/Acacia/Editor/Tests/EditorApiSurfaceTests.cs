using System.Numerics;
using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Packages;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;
using EditorLauncher = Acacia.Editor.Launcher.Launcher;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void EditorAssembly_IsSeparateFromEngineRuntimeAssembly()
    {
        var engineReferences = typeof(Component).Assembly.GetReferencedAssemblies();

        Assert.DoesNotContain(engineReferences, reference => reference.Name == "Acacia.Editor");
    }

    [Fact]
    public void EditorStubs_ReportMissingBridge()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
        Assert.Throws<EditorBridgeUnavailableException>(() => WorldNodes.GetRootNodes());
    }

    [Fact]
    public void EditorBridge_DelegatesThroughInstalledBridge()
    {
        var bridge = new RecordingBridge();
        var session = new EditorSession(
            "/project",
            "project",
            new Version(1, 2, 3),
            IsDirty: false,
            PlayModeState.Edit
        );
        var roots = Array.Empty<WorldNodeInfo>();
        bridge.ReturnValues[EditorRoutes.EDITOR_APPLICATION_SESSION] = session;
        bridge.ReturnValues[EditorRoutes.WORLD_WORLD_NODES_GET_ROOT_NODES] = roots;
        bridge.ReturnValues[EditorRoutes.WORLD_WORLD_DOCUMENT_PATH] = "assets/worlds/main.acacia";

        using (EditorApi.InstallBridge(bridge))
        {
            Assert.Equal(session, EditorApplication.Session);
            Assert.Same(roots, WorldNodes.GetRootNodes());
            Assert.Equal("assets/worlds/main.acacia", new WorldDocument(new WorldDocumentId("main")).Path);
            EditorApplication.EnterPlayMode();
        }

        Assert.Contains(bridge.Calls, call => call.Api == EditorRoutes.EDITOR_APPLICATION_SESSION);
        Assert.Contains(bridge.Calls, call => call.Api == EditorRoutes.WORLD_WORLD_NODES_GET_ROOT_NODES);
        Assert.Contains(bridge.Calls, call => call.Api == EditorRoutes.WORLD_WORLD_DOCUMENT_PATH);
        Assert.Contains(bridge.Calls, call => call.Api == EditorRoutes.EDITOR_APPLICATION_ENTER_PLAY_MODE);
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
    }

    [Fact]
    public void EditorBridgeRouter_DispatchesTypedAndVoidRoutes()
    {
        IReadOnlyDictionary<string, object?>? receivedArguments = null;
        var session = new EditorSession("/project", "project", new Version(1, 2, 3), IsDirty: true, PlayModeState.Edit);
        var router = new EditorBridgeRouter()
            .Register(EditorRoutes.EDITOR_APPLICATION_SESSION, _ => session)
            .Register(EditorRoutes.WORLD_WORLD_NODES_RENAME, arguments =>
            {
                receivedArguments = arguments;
            });

        using (EditorApi.InstallBridge(router))
        {
            Assert.Equal(session, EditorApplication.Session);
            EditorApi.Invoke(
                EditorRoutes.WORLD_WORLD_NODES_RENAME,
                EditorApi.Arg("node", default(NodeRef)),
                EditorApi.Arg("name", "Player")
            );
        }

        Assert.NotNull(receivedArguments);
        Assert.Equal(default(NodeRef), receivedArguments["node"]);
        Assert.Equal("Player", receivedArguments["name"]);
    }

    [Fact]
    public void EditorBridgeRouter_ReportsMissingRoutes()
    {
        var router = new EditorBridgeRouter();

        using (EditorApi.InstallBridge(router))
        {
            var exception = Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
            Assert.Contains(EditorRoutes.EDITOR_APPLICATION_SESSION, exception.Message);
        }
    }

    [Fact]
    public void EditorFacades_ForwardBridgeArguments()
    {
        var bridge = new RecordingBridge();
        var viewportId = new ViewportId("world");
        var worldDocumentId = new WorldDocumentId("main");
        var importOptions = new AssetImportOptions(Force: true);

        using (EditorApi.InstallBridge(bridge))
        {
            WorldNodes.Rename(default, "Player");
            new WorldDocument(worldDocumentId).SaveAs("assets/worlds/alt.acacia");
            new Viewport(viewportId).ActiveTool = ViewportTool.Move;
            EditorAssets.Import("assets/hero.png", importOptions);
        }

        var rename = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.World.WorldNodes.Rename");
        Assert.Equal(default(NodeRef), rename.Arguments["node"]);
        Assert.Equal("Player", rename.Arguments["name"]);

        var saveAs = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.World.WorldDocument.SaveAs");
        Assert.Equal(worldDocumentId, saveAs.Arguments["id"]);
        Assert.Equal("assets/worlds/alt.acacia", saveAs.Arguments["path"]);

        var setActiveTool = Assert.Single(bridge.Calls, call =>
            call.Api == "Acacia.Editor.Viewports.Viewport.ActiveTool"
        );
        Assert.Equal(viewportId, setActiveTool.Arguments["id"]);
        Assert.Equal(ViewportTool.Move, setActiveTool.Arguments["value"]);

        var import = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Import");
        Assert.Equal(new[] { "assets/hero.png" }, import.Arguments["paths"]);
        Assert.Equal(true, import.Arguments["force"]);
    }

    [Fact]
    public void EditorAssets_ReimportForcesAnImportOfTheAssetsPath()
    {
        var host = new RecordingHost();
        var importJob = new EditorJobStart(7, "Importing assets/hero.png.");
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.GetPath"] = "assets/hero.png";
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.Import"] = importJob;

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            Assert.Equal(importJob, EditorAssets.Reimport(default));
        }

        var import = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Import");
        Assert.Equal(new[] { "assets/hero.png" }, import.Arguments["paths"]);
        Assert.Equal(true, import.Arguments["force"]);
    }

    [Fact]
    public void EditorHostBridge_ForwardsCallsAndArguments()
    {
        var host = new RecordingHost();
        var session = new EditorSession(
            "/project",
            "project",
            new Version(1, 2, 3),
            IsDirty: false,
            PlayModeState.Edit
        );
        var importJob = new EditorJobStart(7, "Importing assets/hero.png.");
        var importOptions = new AssetImportOptions(Force: true);
        var refreshOptions = new AssetRefreshOptions(AssetRefreshMode.ImportStale);
        var refreshResult = new AssetRefreshResult(AssetCount: 4, StaleCount: 2, ImportedCount: 2);
        host.ReturnValues["Acacia.Editor.EditorApplication.Session"] = session;
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.Import"] = importJob;
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.Refresh"] = refreshResult;

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            Assert.Equal(session, EditorApplication.Session);
            WorldNodes.Rename(default, "Player");
            Assert.Equal(importJob, EditorAssets.Import("assets/hero.png", importOptions));
            Assert.Equal(refreshResult, EditorAssets.Refresh(refreshOptions));
            EditorUndo.Undo();
            EditorLauncher.OpenProject("/project");
        }

        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.EditorApplication.Session");

        var rename = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.World.WorldNodes.Rename");
        Assert.Equal(default(NodeRef), rename.Arguments["node"]);
        Assert.Equal("Player", rename.Arguments["name"]);

        var import = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Import");
        Assert.Equal(new[] { "assets/hero.png" }, import.Arguments["paths"]);
        Assert.Equal(true, import.Arguments["force"]);

        var refresh = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Refresh");
        Assert.Equal(refreshOptions, refresh.Arguments["options"]);
        Assert.Equal(typeof(AssetRefreshResult), refresh.ExpectedResultType);

        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.Undo.EditorUndo.Undo");
        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.Launcher.Launcher.OpenProject");
        Assert.Contains(host.Calls, call =>
            call.Api == "Acacia.Editor.EditorApplication.Session" && call.ExpectedResultType == typeof(EditorSession)
        );
        Assert.Contains(host.Calls, call =>
            call.Api == "Acacia.Editor.Launcher.Launcher.OpenProject" && call.ExpectedResultType is null
        );
    }

    [Fact]
    public void EditorHostBridge_CoversPublicStaticEditorFacade()
    {
        var host = new RecordingHost();

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            foreach (var member in StaticEditorFacadeMembers())
            {
                var exception = Record.Exception(member.Invoke);
                Assert.False(
                    exception is EditorBridgeUnavailableException
                        || (exception as TargetInvocationException)?.InnerException is EditorBridgeUnavailableException,
                    $"Unexpected missing bridge for {member.Name}"
                );
            }
        }

        Assert.NotEmpty(host.Calls);
    }

    [Fact]
    public void EditorHostBridge_MapsHostErrorsToEditorExceptions()
    {
        var host = new RecordingHost();
        host.Errors["Acacia.Editor.EditorApplication.Session"] = new EditorHostError(
            EditorHostErrorKind.MissingRoute,
            "Missing session route."
        );

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var missingRoute = Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
            Assert.Contains("Missing session route.", missingRoute.Message);
        }

        host = new RecordingHost();
        host.Errors["Acacia.Editor.Assets.EditorAssets.Import"] = new EditorHostError(
            EditorHostErrorKind.InvalidArguments,
            "Invalid import path."
        );

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var invalidArguments = Assert.Throws<ArgumentException>(() => EditorAssets.Import("assets/hero.png"));
            Assert.Contains("Invalid import path.", invalidArguments.Message);
        }

        host = new RecordingHost();
        host.Errors["Acacia.Editor.Launcher.Launcher.OpenProject"] = new EditorHostError(
            EditorHostErrorKind.HostFailure,
            "Open failed."
        );

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var hostFailure = Assert.Throws<InvalidOperationException>(() => EditorLauncher.OpenProject("/project"));
            Assert.Contains("Open failed.", hostFailure.Message);
        }
    }

    [Fact]
    public void EditorHostBridge_ReportsWrongReturnTypes()
    {
        var host = new RecordingHost();
        host.ReturnValues["Acacia.Editor.EditorApplication.Session"] = "not a session";

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var exception = Assert.Throws<InvalidOperationException>(() => EditorApplication.Session);
            Assert.Contains("Acacia.Editor.EditorApplication.Session", exception.Message);
            Assert.Contains(typeof(EditorSession).FullName!, exception.Message);
        }
    }

    [Fact]
    public void NativeEditorHost_SerializesAssetImportOptionsForRustHost()
    {
        var transport = new RecordingTransport();
        transport.ResponseJson = HostSuccessJobStart("7", "Importing assets/hero.png.");
        var importOptions = new AssetImportOptions(Force: true);

        using (EditorApi.InstallNativeHost(transport))
        {
            Assert.Equal(
                new EditorJobStart(7, "Importing assets/hero.png."),
                EditorAssets.Import("assets/hero.png", importOptions)
            );

            transport.ResponseJson = HostSuccessJobStart("null", "Imported assets/hero.png.");
            Assert.Null(EditorAssets.Import("assets/hero.png", importOptions).JobId);
        }

        using var document = JsonDocument.Parse(transport.RequestJson!);
        var root = document.RootElement;
        Assert.Equal("Acacia.Editor.Assets.EditorAssets.Import", root.GetProperty("api").GetString());
        Assert.Equal(2, root.EnumerateObject().Count());
        var arguments = root.GetProperty("arguments");
        Assert.Equal(2, arguments.EnumerateObject().Count());
        var path = Assert.Single(arguments.GetProperty("paths").EnumerateArray());
        Assert.Equal("assets/hero.png", path.GetString());
        Assert.True(arguments.GetProperty("force").GetBoolean());
    }

    [Fact]
    public void NativeEditorHost_SerializesAssetRefreshOptionsForRustHost()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = HostSuccessAssetRefreshResult(assetCount: 7, staleCount: 3, importedCount: 3),
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            var result = EditorAssets.Refresh(new AssetRefreshOptions(AssetRefreshMode.ImportStale));

            Assert.Equal(7, result.AssetCount);
            Assert.Equal(3, result.StaleCount);
            Assert.Equal(3, result.ImportedCount);
        }

        using var document = JsonDocument.Parse(transport.RequestJson!);
        var root = document.RootElement;
        Assert.Equal("Acacia.Editor.Assets.EditorAssets.Refresh", root.GetProperty("api").GetString());
        Assert.Equal(2, root.EnumerateObject().Count());
        var options = root.GetProperty("arguments").GetProperty("options");
        Assert.Equal("ImportStale", options.GetProperty("mode").GetString());
    }

    [Theory]
    [InlineData(NodeDimension.General, "general")]
    [InlineData(NodeDimension.D2, "2d")]
    [InlineData(NodeDimension.D3, "3d")]
    public void NativeEditorHost_SerializesNodeCreateDimensionForRustHost(NodeDimension dimension, string expectedKey)
    {
        var transport = new RecordingTransport { ResponseJson = HostSuccessString("node-1") };

        using (EditorApi.InstallNativeHost(transport))
        {
            var node = WorldNodes.CreateNode(new NodeCreateOptions("Manager", dimension));
            Assert.Equal("node-1", node.Value);
        }

        using var document = JsonDocument.Parse(transport.RequestJson!);
        var options = document.RootElement.GetProperty("arguments").GetProperty("options");
        Assert.Equal("Manager", options.GetProperty("name").GetString());
        Assert.Equal(expectedKey, options.GetProperty("dimension").GetString());
    }

    [Fact]
    public void NativeEditorHost_SerializesExplicitGeneralNodeCreateDimension()
    {
        var transport = new RecordingTransport { ResponseJson = HostSuccessString("node-1") };

        using (EditorApi.InstallNativeHost(transport))
        {
            WorldNodes.CreateNode(new NodeCreateOptions("Solo", NodeDimension.General));
        }

        using var document = JsonDocument.Parse(transport.RequestJson!);
        var options = document.RootElement.GetProperty("arguments").GetProperty("options");
        Assert.Equal("general", options.GetProperty("dimension").GetString());
    }

    [Fact]
    public void NativeEditorHost_MapsSessionResponses()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = """
                {
                  "value": {
                    "projectPath": "/project",
                    "projectName": "project",
                    "engineVersion": "1.2.3",
                    "isDirty": true,
                    "playModeState": "Edit"
                  },
                  "error": null,
                  "message": "",
                  "refreshHints": []
                }
                """,
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            var session = EditorApplication.Session;
            Assert.Equal("/project", session.ProjectPath);
            Assert.Equal("project", session.ProjectName);
            Assert.Equal(new Version(1, 2, 3), session.EngineVersion);
            Assert.True(session.IsDirty);
            Assert.Equal(PlayModeState.Edit, session.PlayModeState);
        }
    }

    [Fact]
    public void NativeEditorHost_MapsHeadlessWorldAndAssetResponses()
    {
        var transport = new RecordingTransport();
        var asset = AssetId.New();
        transport.ResponsesByApi["Acacia.Editor.World.WorldNodes.GetTransform3D"] = """
            {
              "value": {
                "position": [1.0, 2.0, 3.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "scale": [4.0, 5.0, 6.0]
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Assets.EditorAssets.Search"] = $$"""
            {
              "value": {
                "assets": [
                  {
                    "id": "{{asset}}",
                    "name": "hero.png",
                    "path": "textures/hero.png",
                    "typeName": "Texture",
                    "lifecycleState": "Imported"
                  }
                ],
                "totalCount": 1
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorConsole.GetCommands"] = """
            {
              "value": [
                {
                  "id": "clear",
                  "displayName": "Clear",
                  "description": "Clear editor console entries.",
                  "usage": "clear"
                }
              ],
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorConsole.Execute"] = """
            {
              "value": {
                "success": true,
                "message": "Console cleared."
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;

        using (EditorApi.InstallNativeHost(transport))
        {
            var transform = WorldNodes.GetTransform3D(default);
            Assert.Equal(new Vector3(1.0f, 2.0f, 3.0f), transform.Position);
            Assert.Equal(new Vector3(4.0f, 5.0f, 6.0f), transform.Scale);

            var search = EditorAssets.Search(new AssetSearchQuery("hero"));
            Assert.Equal(1, search.TotalCount);
            Assert.Equal(asset, search.Assets[0].Id);
            Assert.Equal("textures/hero.png", search.Assets[0].Path);

            var commands = EditorConsole.GetCommands();
            Assert.Equal("clear", commands[0].Id);
            var clear = EditorConsole.Execute("clear");
            Assert.True(clear.Success);
        }
    }

    [Fact]
    public void NativeEditorHost_SerializesConsoleFilterAndErrorPause()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = """
                {
                  "value": [],
                  "error": null,
                  "message": "",
                  "refreshHints": []
                }
                """,
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            _ = EditorConsole.GetEntries(
                new ConsoleLogFilter(
                    MinimumLevel: ConsoleLogLevel.Warning,
                    Search: "missing",
                    Category: "validation",
                    IncludeCollapsed: true
                )
            );
            EditorConsole.SetErrorPauseEnabled(true);
        }

        Assert.Equal("Acacia.Editor.Diagnostics.EditorConsole.GetEntries", RequestApi(transport.RequestJsons[0]));
        using (var document = JsonDocument.Parse(transport.RequestJsons[0]))
        {
            var filter = document.RootElement.GetProperty("arguments").GetProperty("filter");
            Assert.Equal("Warning", filter.GetProperty("minimumLevel").GetString());
            Assert.Equal("missing", filter.GetProperty("search").GetString());
            Assert.Equal("validation", filter.GetProperty("category").GetString());
            Assert.True(filter.GetProperty("includeCollapsed").GetBoolean());
        }

        Assert.Equal(
            "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
            RequestApi(transport.RequestJsons[1])
        );
        using (var document = JsonDocument.Parse(transport.RequestJsons[1]))
        {
            var root = document.RootElement;
            Assert.Equal(2, root.EnumerateObject().Count());
            Assert.True(root.GetProperty("arguments").GetProperty("enabled").GetBoolean());
        }
    }

    [Fact]
    public void NativeEditorHost_MapsEnginePackageRoutes()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.Packages.EnginePackages.GetPackages"] = HostSuccessEnginePackageState();
        transport.ResponsesByApi["Acacia.Editor.Packages.EnginePackages.SetEnabled"] =
            HostSuccessEnginePackageSelection();

        using (EditorApi.InstallNativeHost(transport))
        {
            var state = EnginePackages.GetPackages();
            Assert.Contains("acacia-core", state.Enabled);
            Assert.Contains(state.Packages, package => package.Id == "acacia-ui" && package.Enabled);

            var selection = EnginePackages.SetEnabled(["acacia-ui", "acacia-rendering2d"]);
            Assert.Equal(["acacia-ui"], selection.Requested);
            Assert.Contains("acacia-core", selection.Enabled);
        }

        Assert.Equal("Acacia.Editor.Packages.EnginePackages.SetEnabled", RequestApi(transport.RequestJsons[1]));
        using var document = JsonDocument.Parse(transport.RequestJsons[1]);
        var enabled = document.RootElement.GetProperty("arguments").GetProperty("enabled");
        Assert.Equal("acacia-ui", enabled[0].GetString());
        Assert.Equal("acacia-rendering2d", enabled[1].GetString());
    }

    [Fact]
    public void NativeEditorHost_MapsEditorProfilerRoutes()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.Target"] = """
            {
              "value": "PlayMode",
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.Config"] = """
            {
              "value": {
                "enabled": true,
                "detailLevel": "Detailed",
                "gpuProfiling": true,
                "ringBufferCapacity": 600
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        const string frameJson = """
            {
              "frameNumber": 9,
              "totalUs": 2500.0,
              "droppedSpans": 0,
              "phases": {
                "earlyUpdateUs": 100.0,
                "fixedUpdateUs": 0.0,
                "updateUs": 1500.0,
                "lateUpdateUs": 200.0,
                "preRenderUs": 100.0,
                "renderUs": 500.0,
                "postRenderUs": 100.0,
                "fixedUpdateIterations": 1
              },
              "systems": [
                {
                  "name": "render",
                  "phase": "Render",
                  "startUs": 100.0,
                  "durationUs": 500.0,
                  "threadIndex": 0,
                  "exclusive": false
                }
              ],
              "spans": [
                { "name": "frame", "startUs": 0.0, "durationUs": 2500.0, "depth": 0, "threadId": 1 }
              ],
              "counters": [
                { "name": "drawCalls", "value": 42 }
              ],
              "gauges": [
                { "name": "fps", "value": 60.0 }
              ],
              "gpuPasses": [
                { "name": "main", "durationUs": 400.0 }
              ]
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.GetSnapshot"] = $$"""
            {
              "value": {
                "target": "PlayMode",
                "summaries": [{ "frameNumber": 9, "totalUs": 2500.0 }],
                "selectedFrame": {{frameJson}}
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.GetFrame"] = $$"""
            { "value": {{frameJson}}, "error": null, "message": "", "refreshHints": [] }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.GetFrames"] = $$"""
            { "value": [{{frameJson}}], "error": null, "message": "", "refreshHints": [] }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.Clear"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.Pause"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.Resume"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorProfiler.ExportChromeTrace"] = """
            { "value": "[]", "error": null, "message": "", "refreshHints": [] }
            """;

        using (EditorApi.InstallNativeHost(transport))
        {
            Assert.Equal(ProfilerTarget.PlayMode, EditorProfiler.Target);
            EditorProfiler.Target = ProfilerTarget.Remote;
            var cfg = EditorProfiler.Config;
            Assert.True(cfg.Enabled);
            Assert.Equal(ProfilerDetailLevel.Detailed, cfg.DetailLevel);
            Assert.True(cfg.GpuProfiling);
            Assert.Equal(600, cfg.RingBufferCapacity);
            EditorProfiler.Config = cfg;

            var snap = EditorProfiler.GetSnapshot(9);
            Assert.Equal(ProfilerTarget.PlayMode, snap.Target);
            Assert.Single(snap.Summaries);
            Assert.NotNull(snap.SelectedFrame);
            Assert.Equal(42L, snap.SelectedFrame!.Counters[0].Value);
            Assert.Equal(60.0, snap.SelectedFrame.Gauges[0].Value);

            var frame = EditorProfiler.GetFrame(9);
            Assert.Equal("render", frame.Systems[0].Name);
            var frames = EditorProfiler.GetFrames(new ProfilerFrameRange(9, 9));
            Assert.Single(frames);
            EditorProfiler.Clear();
            EditorProfiler.Pause();
            EditorProfiler.Resume();
            Assert.Equal("[]", EditorProfiler.ExportChromeTrace(new ProfilerFrameRange(9, 9)));
        }

        Assert.Contains(transport.RequestJsons, json =>
            RequestApi(json) == "Acacia.Editor.Diagnostics.EditorProfiler.Target"
            && json.Contains("\"Remote\"", StringComparison.Ordinal)
        );
    }
}
