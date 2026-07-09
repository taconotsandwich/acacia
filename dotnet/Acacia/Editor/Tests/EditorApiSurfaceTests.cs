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
using Acacia.Editor.UI;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Persistence;
using Acacia.UI;
using Acacia.UI.Controls;
using Xunit;
using EditorLauncher = Acacia.Editor.Launcher.Launcher;

namespace Acacia.Editor.Tests;

public sealed class EditorApiSurfaceTests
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

    [Fact]
    public void NativeEditorHost_MapsHeadlessInspectorResponses()
    {
        var transport = new RecordingTransport();
        var component = new ComponentTypeRef("acacia.audio.AudioEmitter", "Audio Emitter");
        transport.ResponsesByApi["Acacia.Editor.Inspection.Inspector.GetComponentSchemas"] =
            InspectorSchemaListJson();
        transport.ResponsesByApi["Acacia.Editor.Inspection.Inspector.GetValue"] =
            PropertyValueJson("Double", "doubleValue", """{ "F64": 0.75 }""");
        transport.ResponsesByApi["Acacia.Editor.Inspection.Inspector.Inspect"] =
            InspectorContextJson();
        transport.ResponsesByApi["Acacia.Editor.Inspection.Inspector.SetValue"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var schemas = Inspector.GetComponentSchemas(default);
            Assert.Single(schemas);
            Assert.Equal(component, schemas[0].ComponentType);
            Assert.Equal(InspectorFieldKind.Float, schemas[0].Properties[0].Kind);
            Assert.Equal(new PropertyPath("gain"), schemas[0].Properties[0].Path);

            var value = Inspector.GetValue(default, component, new PropertyPath("gain"));
            Assert.Equal(PropertyValueKind.Double, value.Kind);
            Assert.Equal(0.75, value.DoubleValue);

            Inspector.SetValue(default, component, new PropertyPath("gain"), PropertyValue.Float(0.5));

            var context = Inspector.Inspect(default(NodeRef));
            Assert.Single(context.Nodes);
            Assert.Equal("Audio Emitter", context.Components[0].Schema.DisplayName);
            Assert.Equal(PropertyValueKind.Double, context.Components[0].Properties[0].Value.Kind);
        }

        var setRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.Inspection.Inspector.SetValue");
        using var document = JsonDocument.Parse(setRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal(
            "acacia.audio.AudioEmitter",
            arguments
                .GetProperty("componentType")
                .GetProperty("Object")
                .GetProperty("stableId")
                .GetProperty("String")
                .GetString());
        Assert.Equal(
            "gain",
            arguments
                .GetProperty("path")
                .GetProperty("String")
                .GetString());
        Assert.Equal(
            "Double",
            arguments
                .GetProperty("value")
                .GetProperty("Object")
                .GetProperty("kind")
                .GetProperty("String")
                .GetString());
        Assert.Equal(
            0.5,
            arguments
                .GetProperty("value")
                .GetProperty("Object")
                .GetProperty("doubleValue")
                .GetProperty("F64")
                .GetDouble());
    }

    [Fact]
    public void NativeEditorHost_MapsValidationErrors()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = """
                {
                  "value": null,
                  "error": {
                    "kind": "Validation",
                    "message": "Invalid import path."
                  },
                  "message": "",
                  "refresh_hints": []
                }
                """,
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            var exception = Assert.Throws<ArgumentException>(
                () => EditorAssets.Import("assets/missing.png"));
            Assert.Contains("Invalid import path.", exception.Message);
        }
    }

    [Fact]
    public void NativeEditorHost_MergesManagedImporterDescriptors()
    {
        var transport = new RecordingTransport
        {
            ResponseJson = HostSuccessImporterList(),
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            AssetImporterRegistry.Register(() => new SampleManagedImporter());
            var importers = AssetImporterRegistry.GetImporters();

            Assert.Contains(importers, importer => importer.Id == "copy");
            Assert.Contains(importers, importer => importer.Id == "managed-sample");
        }
    }

    [Fact]
    public void NativeEditorHost_InvokesManagedImporterAndPostprocessors()
    {
        SampleManagedImporter.OutputAsset = AssetId.New();
        RecordingAssetPostprocessor.Reset();
        var transport = new RecordingTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            AssetPostprocessorRegistry.Register(() => new RecordingAssetPostprocessor());
            AssetImporterRegistry.Register(() => new SampleManagedImporter());
            transport.ResponsesByApi["Acacia.Editor.Assets.ManagedAssetImporter.Commit"] =
                HostSuccessString(SampleManagedImporter.OutputAsset.ToString());

            var result = EditorApi.Invoke<ManagedAssetImportResult>(
                "Acacia.Editor.Assets.ManagedAssetImporter.Invoke",
                EditorApi.Arg("importerId", "managed-sample"),
                EditorApi.Arg("sourcePath", "assets/custom/sample.managed"),
                EditorApi.Arg("options", new AssetImportOptions()));
            var imported = EditorAssets.Import("assets/custom/sample.managed");

            Assert.Equal("assets/custom/sample.managed", result.SourcePath);
            Assert.Contains("assets/shared.dep", result.Dependencies);
            Assert.Equal("red", result.Metadata["color"]);
            Assert.Contains(result.Outputs, output => output.Asset == SampleManagedImporter.OutputAsset);
            Assert.Equal(SampleManagedImporter.OutputAsset, imported);
        }

        Assert.Contains(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.Assets.ManagedAssetImporter.Commit");
        Assert.Contains("assets/custom/sample.managed", RecordingAssetPostprocessor.Preprocessed);
        Assert.Contains(SampleManagedImporter.OutputAsset, RecordingAssetPostprocessor.Postprocessed);
        Assert.Contains(
            RecordingAssetPostprocessor.Batches,
            changes => changes.Any(change => change.Asset == SampleManagedImporter.OutputAsset));
    }

    [Fact]
    public void NativeEditorHost_DelaysManagedPostprocessorsUntilNativeCommitSucceeds()
    {
        SampleManagedImporter.OutputAsset = AssetId.New();
        RecordingAssetPostprocessor.Reset();
        var transport = new RecordingTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            AssetPostprocessorRegistry.Register(() => new RecordingAssetPostprocessor());
            AssetImporterRegistry.Register(() => new SampleManagedImporter());
            transport.ResponsesByApi["Acacia.Editor.Assets.ManagedAssetImporter.Commit"] =
                HostFailure("Validation", "Managed commit failed.");

            var exception = Assert.Throws<ArgumentException>(
                () => EditorAssets.Import("assets/custom/sample.managed"));
            Assert.Contains("Managed commit failed.", exception.Message);
        }

        Assert.Contains("assets/custom/sample.managed", RecordingAssetPostprocessor.Preprocessed);
        Assert.Empty(RecordingAssetPostprocessor.Postprocessed);
        Assert.Empty(RecordingAssetPostprocessor.Batches);
    }

    [Fact]
    public void NativeEditorHost_ReturnsCommittedAssetWhenManagedPostprocessorFails()
    {
        SampleManagedImporter.OutputAsset = AssetId.New();
        var transport = new RecordingTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            AssetPostprocessorRegistry.Register(() => new ThrowingPostprocessAssetPostprocessor());
            AssetImporterRegistry.Register(() => new SampleManagedImporter());
            transport.ResponsesByApi["Acacia.Editor.Assets.ManagedAssetImporter.Commit"] =
                HostSuccessString(SampleManagedImporter.OutputAsset.ToString());

            var imported = EditorAssets.Import("assets/custom/sample.managed");

            Assert.Equal(SampleManagedImporter.OutputAsset, imported);
        }
    }

    [Fact]
    public void NativeEditorHost_IsolatesPostprocessorFailures()
    {
        RecordingAssetPostprocessor.Reset();
        var transport = new RecordingTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            AssetPostprocessorRegistry.Register(() => new ThrowingAssetPostprocessor());
            AssetPostprocessorRegistry.Register(() => new RecordingAssetPostprocessor());

            var exception = Assert.Throws<InvalidOperationException>(
                () => EditorApi.Invoke(
                    "Acacia.Editor.Assets.ManagedAssetPostprocessor.OnPreprocessAsset",
                    EditorApi.Arg("path", "assets/custom/sample.managed")));

            Assert.Contains(nameof(ThrowingAssetPostprocessor), exception.Message);
        }

        Assert.Contains("assets/custom/sample.managed", RecordingAssetPostprocessor.Preprocessed);
    }

    [Fact]
    public void NativeEditorHost_MapsWorldNodeReferencesAcrossCalls()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.World.WorldNodes.GetRootNodes"] =
            HostSuccessWorldNodes();
        transport.ResponsesByApi["Acacia.Editor.World.WorldNodes.Rename"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var root = Assert.Single(WorldNodes.GetRootNodes());
            Assert.Equal("Root", root.Name);
            WorldNodes.Rename(root.Node, "Player");
        }

        var renameRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.World.WorldNodes.Rename");
        using var document = JsonDocument.Parse(renameRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal("world-root", arguments.GetProperty("node").GetProperty("String").GetString());
        Assert.Equal("Player", arguments.GetProperty("name").GetProperty("String").GetString());
    }

    [Fact]
    public void NativeEditorHost_MapsWorldDocumentValuesAndArguments()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.Current"] =
            HostSuccessWorldDocument("assets/worlds/main.acacia", "main");
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.Open"] =
            HostSuccessWorldDocument("assets/worlds/alt.acacia", "alt");
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.Path"] =
            HostSuccessString("assets/worlds/alt.acacia");
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.Name"] =
            HostSuccessString("alt");
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.IsDirty"] =
            HostSuccessBool(true);
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.Roots"] =
            HostSuccessStringList("root", "camera");
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.SaveAs"] =
            HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.World.WorldDocument.Close"] =
            HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var current = WorldDocument.Current;
            Assert.NotNull(current);
            Assert.Equal("assets/worlds/main.acacia", current.Id.Value);

            var opened = WorldDocument.Open("assets/worlds/alt.acacia");
            Assert.Equal("assets/worlds/alt.acacia", opened.Id.Value);
            Assert.Equal("assets/worlds/alt.acacia", opened.Path);
            Assert.Equal("alt", opened.Name);
            Assert.True(opened.IsDirty);
            Assert.Equal(
                new[] { new NodeRef("root"), new NodeRef("camera") },
                opened.Roots);

            opened.SaveAs("assets/worlds/saved.acacia");
            opened.Close();
        }

        var openRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.World.WorldDocument.Open");
        using (var document = JsonDocument.Parse(openRequest))
        {
            var root = document.RootElement;
            Assert.True(root.GetProperty("expects_result").GetBoolean());
            Assert.Equal(
                "assets/worlds/alt.acacia",
                root
                    .GetProperty("arguments")
                    .GetProperty("path")
                    .GetProperty("String")
                    .GetString());
        }

        var saveAsRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.World.WorldDocument.SaveAs");
        using (var document = JsonDocument.Parse(saveAsRequest))
        {
            var arguments = document.RootElement.GetProperty("arguments");
            Assert.Equal(
                "assets/worlds/alt.acacia",
                arguments.GetProperty("id").GetProperty("String").GetString());
            Assert.Equal(
                "assets/worlds/saved.acacia",
                arguments.GetProperty("path").GetProperty("String").GetString());
        }
    }

    [Fact]
    public void NativeEditorHostTransport_LoadsBuiltEditorHostLibrary()
    {
        if (Environment.GetEnvironmentVariable("ACACIA_EDITOR_NATIVE_SMOKE") != "1")
        {
            return;
        }

        var libraryPath = Environment.GetEnvironmentVariable("ACACIA_EDITOR_NATIVE_LIBRARY");
        Assert.False(
            string.IsNullOrWhiteSpace(libraryPath),
            "Set ACACIA_EDITOR_NATIVE_LIBRARY to the built acacia_editor native library.");
        Assert.True(File.Exists(libraryPath), $"Native editor library does not exist: {libraryPath}");

        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(libraryPath);
        using var transport = new NativeEditorHostTransport();
        using (EditorApi.InstallNativeHost(transport))
        {
            Assert.Equal(PlayModeState.Edit, EditorApplication.PlayModeState);
        }
    }

    [Fact]
    public void PublicStaticEditorFacade_ReportsMissingBridge()
    {
        foreach (var member in StaticEditorFacadeMembers())
        {
            var exception = Record.Exception(member.Invoke);
            var bridgeException = exception as EditorBridgeUnavailableException
                ?? (exception as TargetInvocationException)?.InnerException as EditorBridgeUnavailableException;

            Assert.NotNull(bridgeException);
        }
    }

    [Fact]
    public void PublicStaticEditorFacade_IsBridgeCallable()
    {
        var bridge = new RecordingBridge();

        using (EditorApi.InstallBridge(bridge))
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

        Assert.NotEmpty(bridge.Calls);
    }

    private static IEnumerable<StaticFacadeMember> StaticEditorFacadeMembers()
    {
        var assembly = typeof(EditorApplication).Assembly;
        var types = assembly.GetTypes()
            .Where(type => type is { IsClass: true, IsAbstract: true, IsSealed: true, IsPublic: true }
                && type.Namespace?.StartsWith("Acacia.Editor", StringComparison.Ordinal) == true);

        foreach (var type in types)
        {
            foreach (var property in type.GetProperties(BindingFlags.Public | BindingFlags.Static))
            {
                if (property.GetIndexParameters().Length != 0
                    || property.GetMethod is null
                    || ShouldSkipStaticFacadeMember(property.GetMethod))
                {
                    continue;
                }

                yield return new StaticFacadeMember(
                    $"{type.FullName}.{property.Name}",
                    () => property.GetValue(null));
            }

            foreach (var method in type.GetMethods(BindingFlags.Public | BindingFlags.Static))
            {
                if (ShouldSkipStaticFacadeMember(method))
                {
                    continue;
                }

                yield return new StaticFacadeMember(
                    $"{type.FullName}.{method.Name}",
                    () => method.Invoke(null, method.GetParameters().Select(DefaultArgument).ToArray()));
            }
        }
    }

    private static bool ShouldSkipStaticFacadeMember(MethodInfo method)
    {
        return method.IsSpecialName
            || method.ContainsGenericParameters
            || method.GetCustomAttribute<UnmanagedCallersOnlyAttribute>() is not null
            || method.DeclaringType?.Namespace == "Acacia.Editor.Persistence"
            || method.Name == nameof(EditorReflection.IsInspectableComponent);
    }

    private static object? DefaultArgument(ParameterInfo parameter)
    {
        if (parameter.HasDefaultValue)
        {
            return parameter.DefaultValue;
        }

        return parameter.ParameterType.IsValueType
            ? Activator.CreateInstance(parameter.ParameterType)
            : null;
    }

    [Fact]
    public void Inspector_UsesAttachComponentNaming()
    {
        var methods = typeof(Inspector).GetMethods(BindingFlags.Public | BindingFlags.Static);

        Assert.Contains(methods, method => method.Name == "AttachComponent");
        Assert.DoesNotContain(methods, method => method.Name == "AddComponent");
    }

    [Fact]
    public void UndoOperations_UseAttachComponentNotAddComponent()
    {
        var names = Enum.GetNames<EditorOperationKind>();

        Assert.Contains(nameof(EditorOperationKind.AttachComponent), names);
        Assert.DoesNotContain("AddComponent", names);
    }

    [Fact]
    public void PropertyValue_DoesNotExposeRawObjectPayload()
    {
        var publicProperties = typeof(PropertyValue).GetProperties(BindingFlags.Public | BindingFlags.Instance);

        Assert.DoesNotContain(publicProperties, property => property.PropertyType == typeof(object));
    }

    [Fact]
    public void PersistenceEditorSurface_UsesGeneratedSchemas()
    {
        IReadOnlyList<OptionsSection> sections = OptionsProjectSettings.GetSections();
        IReadOnlyList<PersistenceTypeSchema> saveTypes = SaveBrowser.GetSaveTypes();

        Assert.NotNull(sections);
        Assert.NotNull(saveTypes);
    }

    [Fact]
    public void EditorPluginContext_ExposesRegistrationSpine()
    {
        var properties = typeof(EditorPluginContext).GetProperties(BindingFlags.Public | BindingFlags.Instance);
        var methods = typeof(EditorPluginContext).GetMethods(
            BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly);

        Assert.Equal(
            new[]
            {
                "Assets",
                "Build",
                "Commands",
                "Creation",
                "Inspectors",
                "Menus",
                "PlayMode",
                "Shortcuts",
                "Viewports",
                "Windows",
            },
            properties.Select(property => property.Name).OrderBy(name => name, StringComparer.Ordinal).ToArray());
        Assert.DoesNotContain(methods, method => !method.IsSpecialName);

        Assert.Contains(typeof(EditorCommandRegistry).GetMethods(), method => method.Name == "Register");
        Assert.Contains(typeof(EditorMenuRegistry).GetMethods(), method => method.Name == "Add");
        Assert.Contains(typeof(EditorShortcutRegistry).GetMethods(), method => method.Name == "Bind");
        Assert.Contains(typeof(EditorWindowRegistrationRegistry).GetMethods(), method => method.Name == "Register");
        Assert.Contains(typeof(EditorCreationRegistry).GetMethods(), method => method.Name == "RegisterNode");
        Assert.Contains(typeof(EditorAssetRegistry).GetMethods(), method => method.Name == "RegisterAction");
        Assert.Contains(typeof(EditorAssetRegistry).GetMethods(), method => method.Name == "RegisterPreviewProvider");
        Assert.Contains(typeof(EditorAssetRegistry).GetMethods(), method => method.Name == "RegisterImporter");
        Assert.Contains(typeof(EditorAssetRegistry).GetMethods(), method => method.Name == "RegisterPostprocessor");
        Assert.Contains(typeof(EditorInspectorRegistry).GetMethods(), method => method.Name == "Register");
        Assert.Contains(typeof(EditorViewportRegistry).GetMethods(), method => method.Name == "RegisterTool");
        Assert.Contains(typeof(EditorViewportRegistry).GetMethods(), method => method.Name == "RegisterOverlay");
        Assert.Contains(typeof(EditorViewportRegistry).GetMethods(), method => method.Name == "RegisterGizmo");
        Assert.Contains(typeof(EditorBuildRegistry).GetMethods(), method => method.Name == "RegisterProcessor");
        Assert.Contains(typeof(EditorPlayModeRegistry).GetMethods(), method => method.Name == "RegisterStateChanged");
        Assert.Contains(typeof(EditorPlayModeRegistry).GetMethods(), method => method.Name == "UnregisterStateChanged");
    }

    [Fact]
    public void EditorPluginLifecycle_RequiresExplicitEnableAndDisable()
    {
        var enable = typeof(EditorPlugin).GetMethod(nameof(EditorPlugin.OnEnable))!;
        var disable = typeof(EditorPlugin).GetMethod(nameof(EditorPlugin.OnDisable))!;

        Assert.True(enable.IsAbstract);
        Assert.True(disable.IsAbstract);
    }

    [Fact]
    public void EditorSurface_IncludesUiAndBuildLayers()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorPanels.OpenPanels);
        Assert.Throws<EditorBridgeUnavailableException>(() => BuildPipeline.GetProfiles());
    }

    [Fact]
    public void EditorSurface_IncludesLauncherDiagnosticsAndReflectionLayers()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorLauncher.RecentProjects);
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorConsole.GetEntries());
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorReflection.GetInspectableTypes());
    }

    [Fact]
    public void BuildOptions_DefaultWaitsForCompletion()
    {
        Assert.True(BuildOptions.Default.WaitForCompletion);
        Assert.True(new BuildOptions().WaitForCompletion);
    }

    [Fact]
    public void SharedUiApi_ExposesRetainedDocumentAndPanelModel()
    {
        var document = new UiDocument();
        var panel = new UiPanel { Document = document };
        var button = new Button { Name = "save", Text = "Save" };
        document.Root.Add(button);

        Assert.Same(document.Root, panel.Root);
        Assert.Same(button, panel.Q<Button>("save"));
        Assert.Same(button, document.Root.Query<Button>("#save"));
        Assert.Equal("Save", button.Text);
    }

    [Fact]
    public void PublicEditorUiApiSurface_IsFrozen()
    {
        var publicTypes = typeof(EditorPanels).Assembly.GetTypes()
            .Where(type => type.IsPublic
                && type.Namespace == "Acacia.Editor.UI")
            .Select(type => type.FullName!)
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(
            new[]
            {
                "Acacia.Editor.UI.EditorPanelDescriptor",
                "Acacia.Editor.UI.EditorPanelDock",
                "Acacia.Editor.UI.EditorPanels",
                "Acacia.Editor.UI.EditorTheme",
                "Acacia.Editor.UI.UiDocumentChangeEvent",
            },
            publicTypes);

        AssertStaticSurface(
            typeof(EditorPanels),
            properties: new[] { "OpenPanels" },
            methods: new[] { "Open", "OpenDocument", "ParseDocument", "Register" },
            events: new[] { "Changed" });
        AssertStaticSurface(
            typeof(EditorTheme),
            properties: new[] { "ActiveStyleSheet" },
            methods: new[] { "GetVariable", "SetVariable" },
            events: Array.Empty<string>());
    }

    [Fact]
    public void NativeEditorHost_BacksManagedEditorPanelsAndTheme()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport);
        var changedNames = new List<string>();
        void OnChanged(UiDocumentChangeEvent changed) => changedNames.Add(changed.Name);

        EditorPanels.Changed += OnChanged;
        try
        {
            using (EditorApi.InstallBridge(new EditorHostBridge(host)))
            {
                EditorPanels.Register(
                    new EditorPanelDescriptor("sample", "Sample", EditorPanelDock.Left),
                    () =>
                    {
                        var document = UiDocument.Parse("<Panel><Button name=\"save\" text=\"Save\" /></Panel>");
                        return new UiPanel { Document = document };
                    });

                var opened = EditorPanels.Open("sample");
                var reopened = EditorPanels.Open("sample");

                Assert.Same(opened, reopened);
                Assert.Equal("Save", opened.Q<Button>("save").Text);
                Assert.Same(opened, Assert.Single(EditorPanels.OpenPanels));

                var parsed = EditorPanels.ParseDocument("<Panel><Label name=\"title\">Hello</Label></Panel>", "inspector");
                Assert.Equal("Hello", parsed.Q<Label>("title").Text);

                EditorTheme.SetVariable("--accent", "#f00");
                Assert.Equal("#f00", EditorTheme.GetVariable("--accent"));
                Assert.Contains("--accent: #f00", EditorTheme.ActiveStyleSheet.Content);

                EditorTheme.ActiveStyleSheet = StyleSheet.Parse(":root { --accent: #0f0; }");
                Assert.Equal("#0f0", EditorTheme.GetVariable("--accent"));
            }
        }
        finally
        {
            EditorPanels.Changed -= OnChanged;
        }

        Assert.Contains("sample", changedNames);
        Assert.Contains("inspector", changedNames);
        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void NativeEditorHost_OpenDocumentLoadsHtmlAndRelativeStylesheet()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"acacia-editor-ui-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            File.WriteAllText(Path.Combine(directory, "theme.css"), "Button { color: #f00; }");
            var documentPath = Path.Combine(directory, "tool.html");
            File.WriteAllText(
                documentPath,
                """
                <html>
                  <head><link rel="stylesheet" href="theme.css" /></head>
                  <body><Panel><Button name="save" text="Save" /></Panel></body>
                </html>
                """);

            var transport = new RecordingTransport();
            var host = new NativeEditorHost(transport);
            UiDocumentChangeEvent? changed = null;
            void OnChanged(UiDocumentChangeEvent change) => changed = change;

            EditorPanels.Changed += OnChanged;
            try
            {
                using (EditorApi.InstallBridge(new EditorHostBridge(host)))
                {
                    var panel = EditorPanels.OpenDocument(documentPath);

                    Assert.Equal(documentPath, panel.Document.SourcePath);
                    Assert.Equal("Save", panel.Q<Button>("save").Text);
                    Assert.Equal("#f00", panel.Q<Button>("save").Style.Color);
                    Assert.Same(panel, Assert.Single(EditorPanels.OpenPanels));
                    Assert.NotNull(changed);
                    Assert.Same(panel.Document, changed.Document);
                    Assert.Equal(documentPath, changed.Name);
                }
            }
            finally
            {
                EditorPanels.Changed -= OnChanged;
            }

            Assert.Empty(transport.RequestJsons);
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void NativeEditorHost_ReportsDuplicateManagedUiRegistrations()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport);
        var descriptor = new EditorPanelDescriptor("sample", "Sample", EditorPanelDock.Left);

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorPanels.Register(descriptor, () => new UiPanel());
            var exception = Assert.Throws<ArgumentException>(
                () => EditorPanels.Register(descriptor, () => new UiPanel()));

            Assert.Contains("already registered", exception.Message);
            Assert.Contains("sample", exception.Message);
        }
    }

    [Fact]
    public void NativeEditorHost_BacksManagedEditorWindowsAndMountsRoot()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport);
        var window = new MountedWindow();

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("mounted", "Mounted", "Tests", DockArea.Left),
                () => window);

            Assert.Equal("mounted", Assert.Single(EditorWindowRegistry.GetRegisteredWindows()).Id);

            EditorWindowRegistry.Open("mounted");

            Assert.True(window.EnabledCalled);
            Assert.True(window.CreatedCalled);
            Assert.True(window.Child.IsAttached);
            Assert.Same(window.Panel, window.Child.Panel);
            Assert.Equal(new[] { "mounted" }, EditorWindowRegistry.GetOpenWindows());

            EditorWindowRegistry.Close("mounted");

            Assert.True(window.DisabledCalled);
            Assert.False(window.Root.IsAttached);
            Assert.False(window.Child.IsAttached);
            Assert.Empty(EditorWindowRegistry.GetOpenWindows());
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void NativeEditorHost_BacksManagedEditorDeclarations()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport);
        var commandRan = false;
        AssetActionContext? assetAction = null;

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorCommands.Register(
                new CommandDescriptor("acacia.tests.command", "Test Command", "Tests", "Runs a test command."),
                _ => commandRan = true);
            EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Tests/Test Command", "acacia.tests.command", 10));
            EditorCommands.RegisterShortcut(new ShortcutBinding("acacia.tests.command", "Ctrl+T"));

            EditorCommands.Execute("acacia.tests.command");

            Assert.True(commandRan);
            Assert.Equal("acacia.tests.command", Assert.Single(EditorCommands.GetRegisteredCommands()).Id);
            Assert.Equal("Tests/Test Command", Assert.Single(EditorCommands.GetRegisteredMenuItems()).Path);
            Assert.Equal("Ctrl+T", Assert.Single(EditorCommands.GetRegisteredShortcuts()).Shortcut);
            Assert.Equal("acacia.tests.command", Assert.Single(EditorCommands.Search("test")).Id);

            EditorCreateMenu.Register(new NodeCreationDescriptor(
                "acacia.tests.create.node2d",
                "Create/Node2D",
                "Node2D",
                NodeDimension.D2,
                Array.Empty<ComponentTypeRef>(),
                "rectangle-group",
                0,
                NodeCreationPlacement.Transform2D));
            EditorTools.Register(new EditorToolDescriptor(
                "acacia.tests.tool.move",
                "Move",
                ViewportTool.Move,
                EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
                "move",
                0));
            AssetActionRegistry.Register(
                new AssetActionDescriptor(
                    "acacia.tests.asset.inspect-css",
                    "Assets/Inspect CSS",
                    "Inspect CSS",
                    new[] { ".css" },
                    "document-text",
                    0),
                context => assetAction = context);
            AssetPreviewProviderRegistry.Register(() => new TestPreviewProvider());
            EditorOverlayRegistry.Register(
                new EditorOverlayDescriptor("acacia.tests.overlay", "Overlay", ViewportMode.World, 0),
                () => new TestOverlay());

            var actionContext = new AssetActionContext(
                "acacia.tests.asset.inspect-css",
                AssetId.New(),
                "assets/ui/theme.css",
                new Dictionary<string, string>());
            AssetActionRegistry.Execute(actionContext);

            Assert.Equal("acacia.tests.create.node2d", Assert.Single(EditorCreateMenu.GetNodeEntries()).Id);
            Assert.Equal("acacia.tests.tool.move", Assert.Single(EditorTools.GetRegisteredTools()).Id);
            Assert.Equal("acacia.tests.asset.inspect-css", Assert.Single(AssetActionRegistry.GetRegisteredActions()).Id);
            Assert.Equal("acacia.tests.preview", Assert.Single(AssetPreviewProviderRegistry.GetRegisteredProviders()).Id);
            Assert.Equal("acacia.tests.overlay", Assert.Single(EditorOverlayRegistry.GetRegisteredOverlays()).Id);
            Assert.Equal(actionContext, assetAction);
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void EditorPluginBootstrap_LoadsStartupDeclarations()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(Array.Empty<string>());

        Assert.Contains(declarations.LoadedPluginAssemblies, assembly => assembly == "Acacia.Editor");
        Assert.Contains(declarations.NodeCreations, creation => creation.Id == "acacia.create.general");
        Assert.Contains(declarations.NodeCreations, creation => creation.Id == "acacia.create.camera2d");
        var uiImage = Assert.Single(declarations.NodeCreations, creation => creation.Id == "acacia.create.ui.image");
        Assert.Equal("UICanvas", Assert.Single(uiImage.Components).StableId);
        Assert.DoesNotContain(declarations.NodeCreations, creation =>
            creation.Components.Any(component => component.StableId == "UIElement"));
        Assert.Contains(declarations.Tools, tool => tool.Id == "acacia.tool.move");
    }

    [Fact]
    public void EditorPluginBootstrap_RegistersDefaultManagedMenuCommand()
    {
        // Dogfood finding E23: the Managed menu was wired but had nothing
        // registered, so it rendered permanently empty. Assert the default
        // command both declares itself (menu content exists) and actually
        // runs without throwing (it must work in a fresh project that has
        // never run Build Scripts, since it only reads in-process registries).
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(Array.Empty<string>());

        var command = Assert.Single(
            declarations.Commands, command => command.Id == "acacia.managed.show-info");
        Assert.Equal("Managed", command.Category);
        var menuItem = Assert.Single(
            declarations.MenuItems, item => item.CommandId == "acacia.managed.show-info");
        Assert.Equal("Managed/Show Managed Editor Info", menuItem.Path);

        var host = new NativeEditorHost(new RecordingTransport());
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            BuiltinEditorDeclarations.RegisterDefaults();

            var exception = Record.Exception(() => EditorCommands.Execute("acacia.managed.show-info"));

            Assert.Null(exception);
        }
    }

    [Fact]
    public void EditorPluginBootstrap_LoadsExplicitPluginAndDisablesIt()
    {
        StartupPlugin.Reset();
        SampleInspectorEditor.Reset();
        TestOverlay.Reset();
        TestGizmo.Reset();
        SampleBuildProcessor.Reset();

        using (var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(StartupPlugin).Assembly.Location }))
        {
            Assert.Equal(1, StartupPlugin.EnableCount);
            Assert.Equal(0, StartupPlugin.DisableCount);
            Assert.Contains(session.Declarations.Commands, command => command.Id == StartupPlugin.CommandId);
            Assert.Contains(session.Declarations.MenuItems, menu => menu.CommandId == StartupPlugin.CommandId);
            Assert.Contains(session.Declarations.Shortcuts, shortcut => shortcut.CommandId == StartupPlugin.CommandId);
            Assert.Contains(session.Declarations.Windows, window => window.Id == StartupPlugin.WindowId);
            Assert.Contains(session.Declarations.NodeCreations, creation => creation.Id == StartupPlugin.CreateNodeId);
            Assert.Contains(session.Declarations.Tools, tool => tool.Id == StartupPlugin.ToolId);
            Assert.Contains(session.Declarations.AssetActions, action => action.Id == StartupPlugin.AssetActionId);
            Assert.Contains(session.Declarations.AssetPreviewProviders, provider => provider.Id == "acacia.tests.preview");
            Assert.Contains(session.Declarations.AssetImporters, importer => importer.Id == "managed-sample");
            Assert.Contains(
                session.Declarations.AssetPostprocessors,
                postprocessor => postprocessor.TypeName == typeof(RecordingAssetPostprocessor).FullName);
            Assert.Contains(session.Declarations.Overlays, overlay => overlay.Id == StartupPlugin.OverlayId);
            Assert.Contains(session.Declarations.InspectorEditors, inspector => inspector.Id == StartupPlugin.InspectorId);
            Assert.Contains(
                session.Declarations.BuildProcessors,
                processor => processor.TypeName == typeof(SampleBuildProcessor).FullName);

            EditorCommands.Execute(StartupPlugin.CommandId);
            Assert.Equal(1, StartupPlugin.CommandCount);

            EditorWindowRegistry.Open(StartupPlugin.WindowId);
            Assert.Contains(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());
            EditorWindowRegistry.Close(StartupPlugin.WindowId);
            Assert.DoesNotContain(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());

            InspectorEditorRegistry.Invoke(StartupPlugin.InspectorId, EmptyInspectorContext());
            Assert.Equal(1, SampleInspectorEditor.Invocations);

            var gui = new WorldGuiContext(
                new Viewport(new ViewportId("test-viewport")),
                null,
                Vector2.Zero,
                IsHotControl: false);
            var overlay = EditorOverlayRegistry.CreateOverlay(StartupPlugin.OverlayId, gui);
            Assert.NotNull(overlay);
            Assert.Equal(1, TestOverlay.Created);

            EditorGizmos.InvokeWorldGUI(StartupPlugin.ComponentType, gui);
            EditorGizmos.InvokeDrawGizmos(StartupPlugin.ComponentType, new Viewport(new ViewportId("test-viewport")));
            Assert.Equal(1, TestGizmo.WorldGuiCalls);
            Assert.Equal(1, TestGizmo.DrawCalls);

            var profile = TestBuildProfile();
            var report = TestBuildReport(profile.Id);
            BuildPipeline.RunPreprocessProcessors(profile);
            BuildPipeline.RunPostprocessProcessors(report);
            Assert.Equal(1, SampleBuildProcessor.PreprocessCalls);
            Assert.Equal(1, SampleBuildProcessor.PostprocessCalls);
        }

        Assert.Equal(1, StartupPlugin.DisableCount);
        Assert.True(StartupPlugin.DisableCommandCount > 0);
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorCommands.GetRegisteredCommands());
    }

    [Fact]
    public void NativeEditorHost_RejectsInvalidManagedEditorDeclarations()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport);

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorCommands.Register(
                new CommandDescriptor("acacia.tests.command", "Test Command", "Tests", "Runs a test command."),
                _ => { });

            Assert.Throws<ArgumentException>(
                () => EditorCommands.Register(
                    new CommandDescriptor("acacia.tests.command", "Duplicate", "Tests", "Duplicate."),
                    _ => { }));
            Assert.Throws<ArgumentException>(
                () => EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Tests/Missing", "acacia.tests.missing", 0)));
            Assert.Throws<ArgumentException>(
                () => EditorCreateMenu.Register(new NodeCreationDescriptor(
                    "acacia.tests.bad-general-placement",
                    "Create/Bad",
                    "Bad",
                    NodeDimension.General,
                    Array.Empty<ComponentTypeRef>(),
                    "document",
                    0,
                    NodeCreationPlacement.Transform2D)));
            Assert.Throws<ArgumentException>(
                () => EditorCreateMenu.Register(new NodeCreationDescriptor(
                    "acacia.tests.bad-icon",
                    "Create/Bad Icon",
                    "Bad Icon",
                    NodeDimension.D2,
                    Array.Empty<ComponentTypeRef>(),
                    "not-a-heroicon",
                    0)));
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void NativeEditorHost_BacksManagedInspectorEditorRegistry()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport);
        var descriptor = new InspectorEditorDescriptor(
            "audio-emitter",
            new ComponentTypeRef("acacia.audio.AudioEmitter", "Audio Emitter"),
            "Audio Emitter Inspector",
            Priority: 10);

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            InspectorEditorRegistry.Register(descriptor, () => new SampleInspectorEditor());

            var registered = InspectorEditorRegistry.GetRegisteredEditors();

            Assert.Equal(descriptor, Assert.Single(registered));
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void NativeEditorHost_RunsManagedBuildProcessorsAroundBuildRoute()
    {
        SampleBuildProcessor.Reset();
        var transport = new RecordingTransport();
        var profile = TestBuildProfile();
        transport.ResponsesByApi["Acacia.Editor.Build.BuildPipeline.Build"] =
            HostSuccessBuildReport(profile.Id, BuildResultKind.Succeeded, "/tmp/acacia-player");

        using (EditorApi.InstallBridge(new EditorHostBridge(new NativeEditorHost(transport))))
        {
            BuildPipeline.RegisterProcessor(() => new SampleBuildProcessor());

            var report = BuildPipeline.Build(profile, new BuildOptions
            {
                Clean = true,
                RunAfterBuild = false,
                WaitForCompletion = true,
            });

            Assert.Equal(BuildResultKind.Succeeded, report.Result);
            Assert.Equal("/tmp/acacia-player", report.OutputPath);
        }

        Assert.Equal(1, SampleBuildProcessor.PreprocessCalls);
        Assert.Equal(1, SampleBuildProcessor.PostprocessCalls);
        var buildRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.Build.BuildPipeline.Build");
        using var document = JsonDocument.Parse(buildRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal("desktop-dev", arguments
            .GetProperty("profile")
            .GetProperty("Object")
            .GetProperty("id")
            .GetProperty("String")
            .GetString());
        Assert.True(arguments
            .GetProperty("options")
            .GetProperty("Object")
            .GetProperty("clean")
            .GetProperty("Bool")
            .GetBoolean());
    }

    [Fact]
    public void StableIdTypes_ExposeEmptySentinels()
    {
        Assert.True(ComponentTypeRef.Empty.IsEmpty);
        Assert.True(PropertyPath.Empty.IsEmpty);
        Assert.True(WorldDocumentId.Empty.IsEmpty);
        Assert.True(BuildProfileId.Empty.IsEmpty);
        Assert.True(ViewportId.Empty.IsEmpty);
    }

    [Fact]
    public void ViewportAuthoringSurface_ExposesOptionsAndEditorOnlyNodeState()
    {
        var options = new ViewportOptions();
        var state = new NodeViewportState();
        var worldMethods = typeof(WorldNodes).GetMethods(BindingFlags.Public | BindingFlags.Static);
        var viewportProperties = typeof(Viewport).GetProperties(BindingFlags.Public | BindingFlags.Instance);

        Assert.True(options.ShowGrid);
        Assert.True(options.ShowUiBounds);
        Assert.True(options.ShowCameraFrames);
        Assert.True(options.ShowSelectionOutlines);
        Assert.True(state.VisibleInViewport);
        Assert.True(state.Pickable);
        Assert.False(state.Locked);
        Assert.Contains(worldMethods, method => method.Name == "GetViewportState");
        Assert.Contains(worldMethods, method => method.Name == "SetViewportState");
        Assert.Contains(viewportProperties, property => property.Name == "Options");
    }

    [Fact]
    public void AssetDatabaseSurface_IncludesPathLookupAndRefresh()
    {
        var methods = typeof(EditorAssets).GetMethods(BindingFlags.Public | BindingFlags.Static);

        Assert.Contains(methods, method => method.Name == "GetAssetAtPath");
        Assert.Contains(methods, method => method.Name == "GetPath");
        Assert.Contains(
            methods,
            method =>
            {
                var parameters = method.GetParameters();
                return method.Name == "Refresh"
                    && method.ReturnType == typeof(AssetRefreshResult)
                    && parameters.Length == 1
                    && parameters[0].ParameterType == typeof(AssetRefreshOptions);
            });
        Assert.DoesNotContain(methods, method => method.Name == "Refresh" && method.GetParameters().Length == 0);
    }

    [Fact]
    public void EditorSurface_IncludesImporterAndGizmoExtensionPoints()
    {
        Assert.True(typeof(AssetImporter).IsAbstract);
        Assert.True(typeof(AssetPostprocessor).IsAbstract);
        Assert.True(typeof(EditorGizmo).IsAbstract);
        Assert.True(typeof(EditorOverlay).IsAbstract);
    }

    private sealed class RecordingBridge : IEditorBridge
    {
        public Dictionary<string, object?> ReturnValues { get; } = new();

        public List<(string Api, IReadOnlyDictionary<string, object?> Arguments)> Calls { get; } = new();

        public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
        {
            Calls.Add((api, arguments));
            if (ReturnValues.TryGetValue(api, out var value))
            {
                return (T)value!;
            }

            return default!;
        }

        public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments)
        {
            Calls.Add((api, arguments));
        }
    }

    private static void AssertStaticSurface(
        Type type,
        IReadOnlyList<string> properties,
        IReadOnlyList<string> methods,
        IReadOnlyList<string> events)
    {
        Assert.Equal(
            properties,
            type.GetProperties(BindingFlags.Public | BindingFlags.Static)
                .Select(property => property.Name)
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
        Assert.Equal(
            methods,
            type.GetMethods(BindingFlags.Public | BindingFlags.Static)
                .Where(method => !method.IsSpecialName)
                .Select(method => method.Name)
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
        Assert.Equal(
            events,
            type.GetEvents(BindingFlags.Public | BindingFlags.Static)
                .Select(eventInfo => eventInfo.Name)
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
    }

    private sealed class MountedWindow : EditorWindow
    {
        public Button Child { get; } = new() { Name = "run" };

        public bool EnabledCalled { get; private set; }

        public bool CreatedCalled { get; private set; }

        public bool DisabledCalled { get; private set; }

        public override void OnEnable()
        {
            EnabledCalled = true;
        }

        public override void CreateGUI()
        {
            CreatedCalled = true;
            Root.Add(Child);
        }

        public override void OnDisable()
        {
            DisabledCalled = true;
        }
    }

    private sealed class SampleInspectorEditor : InspectorEditor
    {
        public static int Invocations { get; private set; }

        public static void Reset() => Invocations = 0;

        public override void OnInspectorGUI(InspectorContext context)
        {
            Invocations++;
        }
    }

    private sealed class TestPreviewProvider : AssetPreviewProvider
    {
        public override AssetPreviewProviderDescriptor Descriptor =>
            new("acacia.tests.preview", "Test Preview", new[] { ".css" }, 0);

        public override AssetPreview CreatePreview(AssetInfo asset) =>
            new(asset.Id, 0, 0, Texture: null);
    }

    private sealed class TestOverlay : EditorOverlay
    {
        public static int Created { get; private set; }

        public static void Reset() => Created = 0;

        public override VisualElement CreateOverlay(WorldGuiContext context)
        {
            Created++;
            return new();
        }
    }

    private sealed class TestGizmo : EditorGizmo
    {
        public static int WorldGuiCalls { get; private set; }

        public static int DrawCalls { get; private set; }

        public static void Reset()
        {
            WorldGuiCalls = 0;
            DrawCalls = 0;
        }

        public override void OnWorldGUI(WorldGuiContext context)
        {
            WorldGuiCalls++;
        }

        public override void OnDrawGizmos(Viewport viewport)
        {
            DrawCalls++;
        }
    }

    public sealed class StartupPlugin : EditorPlugin
    {
        public const string CommandId = "acacia.tests.plugin.command";
        public const string WindowId = "acacia.tests.plugin.window";
        public const string CreateNodeId = "acacia.tests.plugin.create-node";
        public const string ToolId = "acacia.tests.plugin.tool";
        public const string AssetActionId = "acacia.tests.plugin.asset-action";
        public const string OverlayId = "acacia.tests.plugin.overlay";
        public const string InspectorId = "acacia.tests.plugin.inspector";
        public const string ComponentStableId = "StartupPluginComponent";

        public static int EnableCount { get; private set; }
        public static int DisableCount { get; private set; }
        public static int CommandCount { get; private set; }
        public static int DisableCommandCount { get; private set; }
        public static ComponentTypeRef ComponentType => new(ComponentStableId, "Startup Plugin Component");

        public static void Reset()
        {
            EnableCount = 0;
            DisableCount = 0;
            CommandCount = 0;
            DisableCommandCount = 0;
        }

        public override void OnEnable(EditorPluginContext editor)
        {
            EnableCount++;
            editor.Commands.Register(
                new CommandDescriptor(CommandId, "Plugin Command", "Tests", "Runs a plugin command."),
                _ => CommandCount++);
            editor.Menus.Add(new MenuItemDescriptor("Tests/Plugin Command", CommandId, 10));
            editor.Shortcuts.Bind(new ShortcutBinding(CommandId, "Ctrl+Shift+T"));
            editor.Windows.Register(
                new EditorWindowDescriptor(WindowId, "Plugin Window", "Tests", DockArea.Right),
                () => new MountedWindow());
            editor.Creation.RegisterNode(new NodeCreationDescriptor(
                CreateNodeId,
                "Create/Test Plugin Node2D",
                "Test Plugin Node2D",
                NodeDimension.D2,
                Array.Empty<ComponentTypeRef>(),
                "rectangle-group",
                10,
                NodeCreationPlacement.Transform2D));
            editor.Viewports.RegisterTool(new EditorToolDescriptor(
                ToolId,
                "Plugin Move",
                ViewportTool.Move,
                EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
                "move",
                10));
            editor.Assets.RegisterAction(
                new AssetActionDescriptor(
                    AssetActionId,
                    "Assets/Test Plugin Action",
                    "Test Plugin Action",
                    new[] { ".css" },
                    "document-text",
                    10),
                _ => { });
            editor.Assets.RegisterPreviewProvider(() => new TestPreviewProvider());
            editor.Assets.RegisterImporter(() => new SampleManagedImporter());
            editor.Assets.RegisterPostprocessor(() => new RecordingAssetPostprocessor());
            editor.Inspectors.Register(
                new InspectorEditorDescriptor(
                    InspectorId,
                    ComponentType,
                    "Startup Plugin Inspector"),
                () => new SampleInspectorEditor());
            editor.Viewports.RegisterOverlay(
                new EditorOverlayDescriptor(OverlayId, "Plugin Overlay", ViewportMode.World, 10),
                () => new TestOverlay());
            editor.Viewports.RegisterGizmo(ComponentType, () => new TestGizmo());
            editor.Build.RegisterProcessor(() => new SampleBuildProcessor());
        }

        public override void OnDisable(EditorPluginContext editor)
        {
            DisableCommandCount = EditorCommands.GetRegisteredCommands().Count;
            DisableCount++;
        }
    }

    private sealed class RecordingHost : IEditorHost
    {
        public Dictionary<string, object?> ReturnValues { get; } = new();

        public Dictionary<string, EditorHostError> Errors { get; } = new();

        public List<EditorHostRequest> Calls { get; } = new();

        public EditorHostResponse Dispatch(EditorHostRequest request)
        {
            Calls.Add(request);
            if (Errors.TryGetValue(request.Api, out var error))
            {
                return new EditorHostResponse(Value: null, error);
            }

            return ReturnValues.TryGetValue(request.Api, out var value)
                ? EditorHostResponse.Success(value)
                : EditorHostResponse.Success();
        }
    }

    private sealed class RecordingTransport : IEditorHostTransport
    {
        public string? RequestJson { get; private set; }

        public List<string> RequestJsons { get; } = new();

        public Dictionary<string, string> ResponsesByApi { get; } = new(StringComparer.Ordinal);

        public string ResponseJson { get; set; } = HostSuccessNull();

        public string Dispatch(string requestJson)
        {
            RequestJson = requestJson;
            RequestJsons.Add(requestJson);
            var api = RequestApi(requestJson);
            return ResponsesByApi.TryGetValue(api, out var response)
                ? response
                : ResponseJson;
        }
    }

    private static string RequestApi(string requestJson)
    {
        using var document = JsonDocument.Parse(requestJson);
        return document.RootElement.GetProperty("api").GetString() ?? string.Empty;
    }

    private static string HostSuccessNull() =>
        """
        {
          "value": null,
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessString(string value) =>
        $$"""
        {
          "value": { "String": "{{value}}" },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessBool(bool value) =>
        $$"""
        {
          "value": { "Bool": {{value.ToString().ToLowerInvariant()}} },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessStringList(params string[] values)
    {
        var listJson = string.Join(
            ", ",
            values.Select(value => $$"""{ "String": "{{value}}" }"""));
        return $$"""
        {
          "value": { "List": [{{listJson}}] },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;
    }

    private static string HostSuccessEnginePackageState() =>
        """
        {
          "value": {
            "Object": {
              "requested": { "List": [{ "String": "acacia-ui" }] },
              "enabled": { "List": [{ "String": "acacia-core" }, { "String": "acacia-ui" }] },
              "packages": {
                "List": [
                  {
                    "Object": {
                      "id": { "String": "acacia-core" },
                      "displayName": { "String": "Acacia Core" },
                      "description": { "String": "Core package." },
                      "required": { "Bool": true },
                      "requires": { "List": [] },
                      "requested": { "Bool": false },
                      "enabled": { "Bool": true }
                    }
                  },
                  {
                    "Object": {
                      "id": { "String": "acacia-ui" },
                      "displayName": { "String": "UI" },
                      "description": { "String": "UI package." },
                      "required": { "Bool": false },
                      "requires": { "List": [{ "String": "acacia-input" }] },
                      "requested": { "Bool": true },
                      "enabled": { "Bool": true }
                    }
                  }
                ]
              }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessEnginePackageSelection() =>
        """
        {
          "value": {
            "Object": {
              "requested": { "List": [{ "String": "acacia-ui" }] },
              "enabled": { "List": [{ "String": "acacia-core" }, { "String": "acacia-ui" }] }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessAssetRefreshResult(
        int assetCount,
        int staleCount,
        int importedCount) =>
        $$"""
        {
          "value": {
            "Object": {
              "assetCount": { "I64": {{assetCount}} },
              "staleCount": { "I64": {{staleCount}} },
              "importedCount": { "I64": {{importedCount}} }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessWorldDocument(string path, string name) =>
        $$"""
        {
          "value": {
            "Object": {
              "id": { "String": "{{path}}" },
              "path": { "String": "{{path}}" },
              "name": { "String": "{{name}}" }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessImporterList() =>
        """
        {
          "value": {
            "List": [
              {
                "Object": {
                  "id": { "String": "copy" },
                  "displayName": { "String": "copy" },
                  "extensions": { "List": [{ "String": "txt" }] },
                  "version": { "U64": 1 }
                }
              }
            ]
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostSuccessBuildReport(
        BuildProfileId profile,
        BuildResultKind result,
        string outputPath) =>
        $$"""
        {
          "value": {
            "Object": {
              "profile": { "String": "{{profile}}" },
              "result": { "String": "{{result}}" },
              "outputPath": { "String": "{{outputPath}}" },
              "durationMs": { "F64": 125.0 },
              "warnings": { "List": [] },
              "errors": { "List": [] }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string HostFailure(string kind, string message) =>
        $$"""
        {
          "value": null,
          "error": {
            "kind": "{{kind}}",
            "message": "{{message}}"
          },
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string InspectorSchemaListJson() =>
        """
        {
          "value": {
            "List": [
              {
                "Object": {
                  "componentType": {
                    "Object": {
                      "stableId": { "String": "acacia.audio.AudioEmitter" },
                      "displayName": { "String": "Audio Emitter" }
                    }
                  },
                  "displayName": { "String": "Audio Emitter" },
                  "source": { "String": "Generated" },
                  "allowMultiple": { "Bool": false },
                  "properties": {
                    "List": [
                      {
                        "Object": {
                          "path": { "String": "gain" },
                          "displayName": { "String": "Gain" },
                          "kind": { "String": "Float" },
                          "typeName": { "String": "f32" },
                          "source": { "String": "Generated" },
                          "isReadOnly": { "Bool": false },
                          "isNullable": { "Bool": false },
                          "group": "Null",
                          "tooltip": "Null",
                          "min": "Null",
                          "max": "Null",
                          "options": { "List": [] }
                        }
                      }
                    ]
                  }
                }
              }
            ]
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string PropertyValueJson(string kind, string fieldName, string fieldValueJson) =>
        $$"""
        {
          "value": {
            "Object": {
              "kind": { "String": "{{kind}}" },
              "{{fieldName}}": {{fieldValueJson}}
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static string InspectorContextJson() =>
        """
        {
          "value": {
            "Object": {
              "nodes": { "List": [{ "String": "root" }] },
              "components": {
                "List": [
                  {
                    "Object": {
                      "schema": {
                        "Object": {
                          "componentType": {
                            "Object": {
                              "stableId": { "String": "acacia.audio.AudioEmitter" },
                              "displayName": { "String": "Audio Emitter" }
                            }
                          },
                          "displayName": { "String": "Audio Emitter" },
                          "source": { "String": "Generated" },
                          "allowMultiple": { "Bool": false },
                          "properties": {
                            "List": [
                              {
                                "Object": {
                                  "path": { "String": "gain" },
                                  "displayName": { "String": "Gain" },
                                  "kind": { "String": "Float" },
                                  "typeName": { "String": "f32" },
                                  "source": { "String": "Generated" },
                                  "isReadOnly": { "Bool": false },
                                  "isNullable": { "Bool": false },
                                  "group": "Null",
                                  "tooltip": "Null",
                                  "min": "Null",
                                  "max": "Null",
                                  "options": { "List": [] }
                                }
                              }
                            ]
                          }
                        }
                      },
                      "properties": {
                        "List": [
                          {
                            "Object": {
                              "schema": {
                                "Object": {
                                  "path": { "String": "gain" },
                                  "displayName": { "String": "Gain" },
                                  "kind": { "String": "Float" },
                                  "typeName": { "String": "f32" },
                                  "source": { "String": "Generated" },
                                  "isReadOnly": { "Bool": false },
                                  "isNullable": { "Bool": false },
                                  "group": "Null",
                                  "tooltip": "Null",
                                  "min": "Null",
                                  "max": "Null",
                                  "options": { "List": [] }
                                }
                              },
                              "value": {
                                "Object": {
                                  "kind": { "String": "Double" },
                                  "doubleValue": { "F64": 0.75 }
                                }
                              },
                              "hasMultipleValues": { "Bool": false },
                              "isOverridden": { "Bool": false }
                            }
                          }
                        ]
                      }
                    }
                  }
                ]
              }
            }
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private static InspectorContext EmptyInspectorContext() =>
        new(Array.Empty<NodeRef>(), Array.Empty<InspectorComponentState>());

    private static BuildProfile TestBuildProfile() =>
        new(
            new BuildProfileId("desktop-dev"),
            "Desktop Dev",
            BuildTarget.MacOS,
            BuildConfiguration.Debug,
            "build/player/macos",
            "assets/node-assets/main.node",
            Development: true,
            Aot: false);

    private static BuildReport TestBuildReport(BuildProfileId profile) =>
        new(
            profile,
            BuildResultKind.Succeeded,
            "build/player/macos",
            TimeSpan.FromMilliseconds(125),
            Array.Empty<string>(),
            Array.Empty<string>());

    private static string HostSuccessWorldNodes() =>
        """
        {
          "value": {
            "List": [
              {
                "Object": {
                  "node": { "String": "world-root" },
                  "name": { "String": "Root" },
                  "parent": "Null",
                  "siblingIndex": { "I64": 0 },
                  "isActive": { "Bool": true }
                }
              }
            ]
          },
          "error": null,
          "message": "",
          "refresh_hints": []
        }
        """;

    private sealed class SampleBuildProcessor : BuildProcessor
    {
        public static int PreprocessCalls { get; private set; }

        public static int PostprocessCalls { get; private set; }

        public static void Reset()
        {
            PreprocessCalls = 0;
            PostprocessCalls = 0;
        }

        public override void OnPreprocessBuild(BuildProfile profile)
        {
            PreprocessCalls++;
        }

        public override void OnPostprocessBuild(BuildReport report)
        {
            PostprocessCalls++;
        }
    }

    private sealed class SampleManagedImporter : AssetImporter
    {
        public static AssetId OutputAsset { get; set; } = AssetId.New();

        public override AssetImporterDescriptor Descriptor =>
            new("managed-sample", "Managed Sample", new[] { "managed" }, 1);

        public override void Import(AssetImportContext context)
        {
            context.AddDependency("assets/shared.dep");
            context.SetMetadata("color", "red");
            context.AddOutput(new ImportedAssetOutput(OutputAsset, context.SourcePath, "ManagedSample"));
        }
    }

    private sealed class RecordingAssetPostprocessor : AssetPostprocessor
    {
        public static List<string> Preprocessed { get; } = new();

        public static List<AssetId> Postprocessed { get; } = new();

        public static List<IReadOnlyList<AssetChangeEvent>> Batches { get; } = new();

        public static void Reset()
        {
            Preprocessed.Clear();
            Postprocessed.Clear();
            Batches.Clear();
        }

        public override void OnPreprocessAsset(string path)
        {
            Preprocessed.Add(path);
        }

        public override void OnPostprocessAsset(AssetInfo asset)
        {
            Postprocessed.Add(asset.Id);
        }

        public override void OnPostprocessAllAssets(IReadOnlyList<AssetChangeEvent> changes)
        {
            Batches.Add(changes.ToArray());
        }
    }

    private sealed class ThrowingAssetPostprocessor : AssetPostprocessor
    {
        public override void OnPreprocessAsset(string path)
        {
            throw new InvalidOperationException("preprocess failed");
        }
    }

    private sealed class ThrowingPostprocessAssetPostprocessor : AssetPostprocessor
    {
        public override void OnPostprocessAsset(AssetInfo asset)
        {
            throw new InvalidOperationException("postprocess failed");
        }
    }

    private sealed record StaticFacadeMember(string Name, Action Invoke);
}
