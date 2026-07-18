using System.Reflection;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.Persistence;
using Acacia.Editor.Reflection;
using Acacia.Editor.World;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Persistence;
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
            PlayModeState.Edit);
        var roots = Array.Empty<WorldNodeInfo>();
        bridge.ReturnValues["Acacia.Editor.EditorApplication.Session"] = session;
        bridge.ReturnValues["Acacia.Editor.World.WorldNodes.GetRootNodes"] = roots;
        bridge.ReturnValues["Acacia.Editor.World.WorldDocument.Path"] = "assets/worlds/main.acacia";

        using (EditorApi.InstallBridge(bridge))
        {
            Assert.Equal(session, EditorApplication.Session);
            Assert.Same(roots, WorldNodes.GetRootNodes());
            Assert.Equal("assets/worlds/main.acacia", new WorldDocument(new WorldDocumentId("main")).Path);
            EditorApplication.EnterPlayMode();
        }

        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.EditorApplication.Session");
        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.World.WorldNodes.GetRootNodes");
        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.World.WorldDocument.Path");
        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.EditorApplication.EnterPlayMode");
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
    }

    [Fact]
    public void EditorBridgeRouter_DispatchesTypedAndVoidRoutes()
    {
        IReadOnlyDictionary<string, object?>? receivedArguments = null;
        var session = new EditorSession(
            "/project",
            "project",
            new Version(1, 2, 3),
            IsDirty: true,
            PlayModeState.Edit);
        var router = new EditorBridgeRouter()
            .Register("Acacia.Editor.EditorApplication.Session", _ => session)
            .Register("Acacia.Editor.World.WorldNodes.Rename", arguments =>
            {
                receivedArguments = arguments;
            });

        using (EditorApi.InstallBridge(router))
        {
            Assert.Equal(session, EditorApplication.Session);
            EditorApi.Invoke(
                "Acacia.Editor.World.WorldNodes.Rename",
                EditorApi.Arg("node", default(NodeRef)),
                EditorApi.Arg("name", "Player"));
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
            Assert.Contains("Acacia.Editor.EditorApplication.Session", exception.Message);
        }
    }

    [Fact]
    public void EditorFacades_ForwardBridgeArguments()
    {
        var bridge = new RecordingBridge();
        var viewportId = new ViewportId("world");
        var worldDocumentId = new WorldDocumentId("main");
        var importOptions = new AssetImportOptions(Force: true, ImporterId: "texture");

        using (EditorApi.InstallBridge(bridge))
        {
            WorldNodes.Rename(default, "Player");
            new WorldDocument(worldDocumentId).SaveAs("assets/worlds/alt.acacia");
            new Viewport(viewportId).Mode = ViewportMode.Play;
            EditorAssets.Import("assets/hero.png", importOptions);
            BuildPipeline.RegisterProcessor<SampleBuildProcessor>(() => new SampleBuildProcessor());
        }

        var rename = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.World.WorldNodes.Rename");
        Assert.Equal(default(NodeRef), rename.Arguments["node"]);
        Assert.Equal("Player", rename.Arguments["name"]);

        var saveAs = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.World.WorldDocument.SaveAs");
        Assert.Equal(worldDocumentId, saveAs.Arguments["id"]);
        Assert.Equal("assets/worlds/alt.acacia", saveAs.Arguments["path"]);

        var setViewportMode = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.Viewports.Viewport.Mode");
        Assert.Equal(viewportId, setViewportMode.Arguments["id"]);
        Assert.Equal(ViewportMode.Play, setViewportMode.Arguments["value"]);

        var import = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Import");
        Assert.Equal("assets/hero.png", import.Arguments["path"]);
        Assert.Equal(importOptions, import.Arguments["options"]);

        var registerProcessor = Assert.Single(
            bridge.Calls,
            call => call.Api == "Acacia.Editor.Build.BuildPipeline.RegisterProcessor");
        Assert.Equal(typeof(SampleBuildProcessor), registerProcessor.Arguments["processorType"]);
        Assert.IsType<Func<SampleBuildProcessor>>(registerProcessor.Arguments["factory"]);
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
            PlayModeState.Edit);
        var importedAsset = new AssetId(Guid.NewGuid());
        var importOptions = new AssetImportOptions(Force: true, ImporterId: "texture");
        var refreshOptions = new AssetRefreshOptions(AssetRefreshMode.ImportStale);
        var refreshResult = new AssetRefreshResult(AssetCount: 4, StaleCount: 2, ImportedCount: 2);
        host.ReturnValues["Acacia.Editor.EditorApplication.Session"] = session;
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.Import"] = importedAsset;
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.Refresh"] = refreshResult;

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            Assert.Equal(session, EditorApplication.Session);
            WorldNodes.Rename(default, "Player");
            Assert.Equal(importedAsset, EditorAssets.Import("assets/hero.png", importOptions));
            Assert.Equal(refreshResult, EditorAssets.Refresh(refreshOptions));
            EditorUndo.Undo();
            EditorLauncher.OpenProject("/project");
        }

        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.EditorApplication.Session");

        var rename = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.World.WorldNodes.Rename");
        Assert.Equal(default(NodeRef), rename.Arguments["node"]);
        Assert.Equal("Player", rename.Arguments["name"]);

        var import = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Import");
        Assert.Equal("assets/hero.png", import.Arguments["path"]);
        Assert.Equal(importOptions, import.Arguments["options"]);

        var refresh = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Refresh");
        Assert.Equal(refreshOptions, refresh.Arguments["options"]);
        Assert.Equal(typeof(AssetRefreshResult), refresh.ExpectedResultType);

        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.Undo.EditorUndo.Undo");
        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.Launcher.Launcher.OpenProject");
        Assert.Contains(
            host.Calls,
            call => call.Api == "Acacia.Editor.EditorApplication.Session"
                && call.ExpectedResultType == typeof(EditorSession));
        Assert.Contains(
            host.Calls,
            call => call.Api == "Acacia.Editor.Launcher.Launcher.OpenProject"
                && call.ExpectedResultType is null);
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
                    $"Unexpected missing bridge for {member.Name}");
            }
        }

        Assert.NotEmpty(host.Calls);
    }

    [Fact]
    public void EditorHostBridge_MapsHostErrorsToEditorExceptions()
    {
        var host = new RecordingHost();
        host.Errors["Acacia.Editor.EditorApplication.Session"] =
            new EditorHostError(EditorHostErrorKind.MissingRoute, "Missing session route.");

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var missingRoute = Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
            Assert.Contains("Missing session route.", missingRoute.Message);
        }

        host = new RecordingHost();
        host.Errors["Acacia.Editor.Assets.EditorAssets.Import"] =
            new EditorHostError(EditorHostErrorKind.InvalidArguments, "Invalid import path.");

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var invalidArguments = Assert.Throws<ArgumentException>(
                () => EditorAssets.Import("assets/hero.png"));
            Assert.Contains("Invalid import path.", invalidArguments.Message);
        }

        host = new RecordingHost();
        host.Errors["Acacia.Editor.Launcher.Launcher.OpenProject"] =
            new EditorHostError(EditorHostErrorKind.HostFailure, "Open failed.");

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var hostFailure = Assert.Throws<InvalidOperationException>(
                () => EditorLauncher.OpenProject("/project"));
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
        var asset = AssetId.New();
        transport.ResponseJson = HostSuccessString(asset.ToString());
        var importOptions = new AssetImportOptions(Force: true, ImporterId: "image");

        using (EditorApi.InstallNativeHost(transport))
        {
            Assert.Equal(asset, EditorAssets.Import("assets/hero.png", importOptions));
        }

        using var document = JsonDocument.Parse(transport.RequestJson!);
        var root = document.RootElement;
        Assert.Equal("Acacia.Editor.Assets.EditorAssets.Import", root.GetProperty("api").GetString());
        Assert.True(root.GetProperty("expects_result").GetBoolean());
        var arguments = root.GetProperty("arguments");
        Assert.Equal("assets/hero.png", arguments.GetProperty("path").GetProperty("String").GetString());
        Assert.True(arguments.GetProperty("force").GetProperty("Bool").GetBoolean());
        Assert.Equal("image", arguments.GetProperty("importerId").GetProperty("String").GetString());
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
        Assert.True(root.GetProperty("expects_result").GetBoolean());
        var options = root
            .GetProperty("arguments")
            .GetProperty("options")
            .GetProperty("Object");
        Assert.Equal("ImportStale", options.GetProperty("mode").GetProperty("String").GetString());
    }

    [Theory]
    [InlineData(NodeDimension.General, "general")]
    [InlineData(NodeDimension.D2, "2d")]
    [InlineData(NodeDimension.D3, "3d")]
    public void NativeEditorHost_SerializesNodeCreateDimensionForRustHost(
        NodeDimension dimension,
        string expectedKey)
    {
        var transport = new RecordingTransport { ResponseJson = HostSuccessString("node-1") };

        using (EditorApi.InstallNativeHost(transport))
        {
            var node = WorldNodes.CreateNode(new NodeCreateOptions("Manager", dimension));
            Assert.Equal("node-1", node.Value);
        }

        using var document = JsonDocument.Parse(transport.RequestJson!);
        var options = document.RootElement.GetProperty("arguments").GetProperty("options").GetProperty("Object");
        Assert.Equal("Manager", options.GetProperty("name").GetProperty("String").GetString());
        Assert.Equal(expectedKey, options.GetProperty("dimension").GetProperty("String").GetString());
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
        var options = document.RootElement.GetProperty("arguments").GetProperty("options").GetProperty("Object");
        Assert.Equal("general", options.GetProperty("dimension").GetProperty("String").GetString());
    }

    [Fact]
    public void NativeEditorHost_MapsSessionResponses()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = """
                {
                  "value": {
                    "Object": {
                      "projectPath": { "String": "/project" },
                      "projectName": { "String": "project" },
                      "engineVersion": { "String": "1.2.3" },
                      "isDirty": { "Bool": true },
                      "playModeState": { "String": "Edit" }
                    }
                  },
                  "error": null,
                  "message": "",
                  "refresh_hints": []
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
                "Object": {
                  "position": { "List": [{ "F64": 1.0 }, { "F64": 2.0 }, { "F64": 3.0 }] },
                  "rotation": { "List": [{ "F64": 0.0 }, { "F64": 0.0 }, { "F64": 0.0 }, { "F64": 1.0 }] },
                  "scale": { "List": [{ "F64": 4.0 }, { "F64": 5.0 }, { "F64": 6.0 }] }
                }
              },
              "error": null,
              "message": "",
              "refresh_hints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Assets.EditorAssets.Search"] = $$"""
            {
              "value": {
                "Object": {
                  "assets": {
                    "List": [
                      {
                        "Object": {
                          "id": { "String": "{{asset}}" },
                          "name": { "String": "hero.png" },
                          "path": { "String": "textures/hero.png" },
                          "typeName": { "String": "Texture" },
                          "lifecycleState": { "String": "Imported" }
                        }
                      }
                    ]
                  },
                  "totalCount": { "U64": 1 }
                }
              },
              "error": null,
              "message": "",
              "refresh_hints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorConsole.GetCommands"] = """
            {
              "value": {
                "List": [
                  {
                    "Object": {
                      "id": { "String": "clear" },
                      "displayName": { "String": "Clear" },
                      "description": { "String": "Clear editor console entries." },
                      "usage": { "String": "clear" }
                    }
                  }
                ]
              },
              "error": null,
              "message": "",
              "refresh_hints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Diagnostics.EditorConsole.Execute"] = """
            {
              "value": {
                "Object": {
                  "success": { "Bool": true },
                  "message": { "String": "Console cleared." }
                }
              },
              "error": null,
              "message": "",
              "refresh_hints": []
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
                  "value": { "List": [] },
                  "error": null,
                  "message": "",
                  "refresh_hints": []
                }
                """,
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            _ = EditorConsole.GetEntries(new ConsoleLogFilter(
                MinimumLevel: ConsoleLogLevel.Warning,
                Search: "missing",
                Category: "validation",
                IncludeCollapsed: true));
            EditorConsole.SetErrorPauseEnabled(true);
        }

        Assert.Equal(
            "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
            RequestApi(transport.RequestJsons[0]));
        using (var document = JsonDocument.Parse(transport.RequestJsons[0]))
        {
            var filter = document.RootElement
                .GetProperty("arguments")
                .GetProperty("filter")
                .GetProperty("Object");
            Assert.Equal("Warning", filter.GetProperty("minimumLevel").GetProperty("String").GetString());
            Assert.Equal("missing", filter.GetProperty("search").GetProperty("String").GetString());
            Assert.Equal("validation", filter.GetProperty("category").GetProperty("String").GetString());
            Assert.True(filter.GetProperty("includeCollapsed").GetProperty("Bool").GetBoolean());
        }

        Assert.Equal(
            "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
            RequestApi(transport.RequestJsons[1]));
        using (var document = JsonDocument.Parse(transport.RequestJsons[1]))
        {
            Assert.True(document.RootElement
                .GetProperty("arguments")
                .GetProperty("enabled")
                .GetProperty("Bool")
                .GetBoolean());
        }
    }

    [Fact]
    public void NativeEditorHost_MapsEnginePackageRoutes()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.Packages.EnginePackages.GetPackages"] =
            HostSuccessEnginePackageState();
        transport.ResponsesByApi["Acacia.Editor.Packages.EnginePackages.SetEnabled"] =
            HostSuccessEnginePackageSelection();

        using (EditorApi.InstallNativeHost(transport))
        {
            var state = EnginePackages.GetPackages();
            Assert.Contains("acacia-core", state.Enabled);
            Assert.Contains(state.Packages, package => package.Id == "acacia-ui" && package.Enabled);

            var selection = EnginePackages.SetEnabled(["acacia-ui", "acacia-render2d"]);
            Assert.Equal(["acacia-ui"], selection.Requested);
            Assert.Contains("acacia-core", selection.Enabled);
        }

        Assert.Equal(
            "Acacia.Editor.Packages.EnginePackages.SetEnabled",
            RequestApi(transport.RequestJsons[1]));
        using var document = JsonDocument.Parse(transport.RequestJsons[1]);
        var enabled = document.RootElement
            .GetProperty("arguments")
            .GetProperty("enabled")
            .GetProperty("List");
        Assert.Equal("acacia-ui", enabled[0].GetProperty("String").GetString());
        Assert.Equal("acacia-render2d", enabled[1].GetProperty("String").GetString());
    }
}
