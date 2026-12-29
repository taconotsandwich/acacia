using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Inspection;
using Acacia.Editor.Reflection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void Open_ReturnsTheOpenInstanceOrOpensOne()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport, () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var created = 0;
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("tests.typed", "Typed", "Tests", DockArea.Right),
                () =>
                {
                    created++;
                    return new TypedWindow();
                }
            );
            Assert.False(EditorWindows.TryFind<TypedWindow>(out var absent));
            Assert.Null(absent);
            var first = EditorWindows.Open<TypedWindow>();
            Assert.Same(first, EditorWindows.Open<TypedWindow>());
            Assert.True(EditorWindows.TryFind<TypedWindow>(out var found));
            Assert.Same(first, found);
            Assert.Equal(1, created);
            var singleError = Assert.Throws<EditorHostException>(() => EditorWindows.OpenNew<TypedWindow>());
            Assert.Equal(EditorHostErrorKind.HostFailure, singleError.Kind);
            first.Close();
            Assert.False(EditorWindows.TryFind<TypedWindow>(out _));
            Assert.NotSame(first, EditorWindows.Open<TypedWindow>());
            Assert.Equal(2, created);
        }
        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void ManagedCommand_PreservesHostErrorKindFromNestedHostCall()
    {
        var transport = new RecordingTransport { ResponseJson = StateFailureJson() };
        using (EditorApi.InstallNativeHost(transport))
        {
            EditorCommands.Register(
                new CommandDescriptor("tests.state-command", "State Command", "Tests", ""),
                commandContext =>
                {
                    _ = EditorApplication.Session;
                }
            );
            var error = Assert.Throws<EditorHostException>(() => EditorCommands.Execute("tests.state-command"));
            Assert.Equal(EditorHostErrorKind.State, error.Kind);
            Assert.Contains("busy", error.Message);
        }
    }

    [Fact]
    public void ManagedWindow_PreservesHostErrorKindFromNestedHostCall()
    {
        var transport = new RecordingTransport { ResponseJson = StateFailureJson() };
        using (EditorApi.InstallNativeHost(transport))
        {
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("tests.state-window", "State Window", "Tests", DockArea.Right),
                () => new StateFailingWindow()
            );
            var enableError = Assert.Throws<EditorHostException>(() => EditorWindows.Open<StateFailingWindow>());
            Assert.Equal(EditorHostErrorKind.State, enableError.Kind);
            Assert.Contains("busy", enableError.Message);

            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("tests.state-factory", "State Factory", "Tests", DockArea.Right),
                () =>
                {
                    _ = EditorApplication.Session;
                    return new FactoryFailingWindow();
                }
            );
            var factoryError = Assert.Throws<EditorHostException>(() => EditorWindows.Open<FactoryFailingWindow>());
            Assert.Equal(EditorHostErrorKind.State, factoryError.Kind);
            Assert.Contains("busy", factoryError.Message);
        }
    }

    [Fact]
    public void ManagedAssetAction_PreservesHostErrorKindFromNestedHostCall()
    {
        var transport = new RecordingTransport { ResponseJson = StateFailureJson() };
        using (EditorApi.InstallNativeHost(transport))
        {
            AssetActionRegistry.Register(
                new AssetActionDescriptor("tests.state-action", "Tests/State", "State", [".txt"], "document", 0),
                actionContext =>
                {
                    _ = EditorApplication.Session;
                }
            );
            var context = new AssetActionContext(
                "tests.state-action",
                AssetId.New(),
                "assets/notes.txt",
                new Dictionary<string, string>()
            );
            var error = Assert.Throws<EditorHostException>(() => AssetActionRegistry.Execute(context));
            Assert.Equal(EditorHostErrorKind.State, error.Kind);
            Assert.Contains("busy", error.Message);
        }
    }

    [Fact]
    public void NativeEditorHost_PreservesHostErrorKindThrownByTransport()
    {
        var transport = new ThrowingTransport(new EditorHostException(EditorHostErrorKind.State, "transport state"));
        using (EditorApi.InstallNativeHost(transport))
        {
            var error = Assert.Throws<EditorHostException>(() => EditorApplication.Session);
            Assert.Equal(EditorHostErrorKind.State, error.Kind);
            Assert.Equal("transport state", error.Message);
        }
    }

    private static string StateFailureJson() =>
        """{"value":null,"error":{"kind":"State","message":"editor is busy"},"message":"","refreshHints":[]}""";

    private sealed class StateFailingWindow : EditorWindow
    {
        public override void OnEnable() => _ = EditorApplication.Session;
    }

    private sealed class FactoryFailingWindow : EditorWindow { }

    private sealed class ThrowingTransport(Exception exception) : IEditorHostTransport
    {
        public string Dispatch(string requestJson) => throw exception;
    }

    [Fact]
    public void OpenNew_OpensIndependentInstancesWhenThePolicyAllows()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor(
                    "tests.multiple",
                    "Multiple",
                    "Tests",
                    DockArea.Right,
                    EditorWindowInstances.Multiple
                ),
                () => new TypedWindow()
            );
            var first = EditorWindows.OpenNew<TypedWindow>();
            var second = EditorWindows.OpenNew<TypedWindow>();
            Assert.NotSame(first, second);
            Assert.Same(first, EditorWindows.Open<TypedWindow>());
            Assert.Equal(2, EditorWindowRegistry.GetOpenWindows().Count);
            first.Close();
            Assert.True(EditorWindows.TryFind<TypedWindow>(out var remaining));
            Assert.Same(second, remaining);
            second.Close();
            Assert.False(EditorWindows.TryFind<TypedWindow>(out _));
        }
    }

    private sealed class TypedWindow : EditorWindow { }

    [Fact]
    public void NativeEditorHost_MapsHeadlessInspectorResponses()
    {
        var transport = new RecordingTransport();
        var component = new ComponentTypeRef("acacia.audio.AudioEmitter", "Audio Emitter");
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.GetComponentSchemas"] = InspectorSchemaListJson();
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.GetValue"] = PropertyValueJson("float", "0.75");
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.Inspect"] = InspectorContextJson();
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.SetValue"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var schemas = Inspector.GetComponentSchemas(default);
            Assert.Single(schemas);
            Assert.Equal(component, schemas[0].ComponentType);
            Assert.Equal(InspectorFieldKind.Float, schemas[0].Properties[0].Kind);
            Assert.Equal(new PropertyPath("gain"), schemas[0].Properties[0].Path);

            var value = Inspector.GetValue(default, component, new PropertyPath("gain"));
            Assert.Equal(PropertyValueKind.Value, value.Kind);
            Assert.Equal(ValueShape.Float, value.Shape);
            Assert.Equal(0.75, value.FloatValue);

            Inspector.SetValue(default(NodeRef), component, new PropertyPath("gain"), PropertyValue.Float(0.5));

            var context = Inspector.Inspect(default(NodeRef));
            Assert.Single(context.Nodes);
            Assert.Equal(7UL, context.Revision);
            Assert.Equal("Audio Emitter", context.Components[0].Schema.DisplayName);
            Assert.Equal(PropertyValueKind.Value, context.Components[0].Properties[0].Value.Kind);
            Assert.Equal(ValueShape.Float, context.Components[0].Properties[0].Value.Shape);
        }

        var setRequest = Assert.Single(transport.RequestJsons, requestJson =>
            RequestApi(requestJson) == "Acacia.Editor.Session.Inspector.SetValue"
        );
        using var document = JsonDocument.Parse(setRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal(
            "acacia.audio.AudioEmitter",
            arguments.GetProperty("componentType").GetProperty("stableId").GetString()
        );
        Assert.Equal("gain", arguments.GetProperty("path").GetString());
        Assert.Equal("Value", arguments.GetProperty("value").GetProperty("kind").GetString());
        Assert.Equal(0.5, arguments.GetProperty("value").GetProperty("value").GetProperty("float").GetDouble());
    }

    [Fact]
    public void InspectorBatchGetAndSetValuesCarryRevisionAndPropagateConflicts()
    {
        var transport = new RecordingTransport();
        var component = new ComponentTypeRef("acacia.audio.AudioEmitter", "Audio Emitter");
        var nodes = new[] { new NodeRef("a"), new NodeRef("b") };
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.GetValues"] = """
            {
              "value": {
                "revision": 12,
                "values": [
                  {
                    "value": { "kind": "Value", "value": { "float": 0.5 } },
                    "hasMultipleValues": true
                  }
                ]
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.SetValues"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.SetValue"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var batch = Inspector.GetValues(nodes, [new PropertyQuery(component, new PropertyPath("gain"))]);
            Assert.Equal(12UL, batch.Revision);
            Assert.True(Assert.Single(batch.Values).HasMultipleValues);

            Inspector.SetValue(nodes, component, new PropertyPath("gain"), PropertyValue.Float(1.0));
            Inspector.SetValues(
                nodes,
                [new PropertyWrite(component, new PropertyPath("gain"), PropertyValue.Float(1.5))],
                expectedRevision: batch.Revision,
                undoLabel: "Batch Gain"
            );

            transport.ResponsesByApi["Acacia.Editor.Session.Inspector.SetValues"] = """
                {
                  "value": null,
                  "error": { "kind": "State", "message": "World revision mismatch: expected 12, current is 13." },
                  "message": "",
                  "refreshHints": []
                }
                """;
            var error = Assert.ThrowsAny<InvalidOperationException>(() =>
                Inspector.SetValues(
                    nodes,
                    [new PropertyWrite(component, new PropertyPath("gain"), PropertyValue.Float(2.0))],
                    expectedRevision: batch.Revision
                )
            );
            Assert.Contains("World revision mismatch", error.Message);
        }
    }

    [Fact]
    public void PropertyValueCarriesArraysAndTables()
    {
        var transport = new RecordingTransport();
        var component = new ComponentTypeRef("acacia.terrain2d.Terrain2D", "Terrain 2D");
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.GetValue"] = """
            {
              "value": {
                "kind": "Array",
                "items": [
                  {
                    "kind": "Table",
                    "fields": {
                      "PositionX": { "kind": "Value", "value": { "float": 1.5 } },
                      "Mode": { "kind": "Enum", "stringValue": "Broken" }
                    }
                  }
                ]
              },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.SetValue"] = HostSuccessNull();
        var items = new List<PropertyValue>
        {
            PropertyValue.Table(
                new Dictionary<string, PropertyValue>
                {
                    ["PositionX"] = PropertyValue.Float(2.0),
                    ["Corner"] = PropertyValue.Bool(false),
                }
            ),
        };
        var points = PropertyValue.Array(items);
        items.Clear();

        using (EditorApi.InstallNativeHost(transport))
        {
            var value = Inspector.GetValue(default, component, new PropertyPath("Points"));
            Assert.Equal(PropertyValueKind.Array, value.Kind);
            var point = Assert.Single(value.Items!);
            Assert.Equal(PropertyValueKind.Table, point.Kind);
            Assert.Equal(1.5, point.Fields!["PositionX"].FloatValue);
            Assert.Equal("Broken", point.Fields["Mode"].StringValue);

            Inspector.SetValue(default(NodeRef), component, new PropertyPath("Points"), points);
        }

        Assert.Single(points.Items!);
        var setRequest = Assert.Single(transport.RequestJsons, requestJson =>
            RequestApi(requestJson) == "Acacia.Editor.Session.Inspector.SetValue"
        );
        using var document = JsonDocument.Parse(setRequest);
        var sent = document.RootElement.GetProperty("arguments").GetProperty("value");
        Assert.Equal("Array", sent.GetProperty("kind").GetString());
        var sentPoint = Assert.Single(sent.GetProperty("items").EnumerateArray());
        Assert.Equal("Table", sentPoint.GetProperty("kind").GetString());
        var sentFields = sentPoint.GetProperty("fields");
        Assert.Equal(2.0, sentFields.GetProperty("PositionX").GetProperty("value").GetProperty("float").GetDouble());
        Assert.False(sentFields.GetProperty("Corner").GetProperty("value").GetProperty("bool").GetBoolean());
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
                  "refreshHints": []
                }
                """,
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            var exception = Assert.Throws<EditorHostException>(() => EditorAssets.Import("assets/missing.png"));
            Assert.Equal(EditorHostErrorKind.Validation, exception.Kind);
            Assert.Contains("Invalid import path.", exception.Message);
        }
    }

    [Fact]
    public void NativeEditorHostWire_PreservesDistinctHostErrorKinds()
    {
        var expected = new (string Wire, EditorHostErrorKind Kind)[]
        {
            ("MissingRoute", EditorHostErrorKind.MissingRoute),
            ("InvalidArguments", EditorHostErrorKind.InvalidArguments),
            ("Project", EditorHostErrorKind.Project),
            ("State", EditorHostErrorKind.State),
            ("Asset", EditorHostErrorKind.Asset),
            ("Validation", EditorHostErrorKind.Validation),
            ("ExternalTool", EditorHostErrorKind.ExternalTool),
            ("Io", EditorHostErrorKind.IO),
            ("HostFailure", EditorHostErrorKind.HostFailure),
        };
        Assert.Equal(Enum.GetValues<EditorHostErrorKind>().Length, expected.Length);

        foreach (var (wire, kind) in expected)
        {
            var responseJson = $$"""
                {
                  "value": null,
                  "error": { "kind": "{{wire}}", "message": "failed: {{wire}}" },
                  "message": "",
                  "refreshHints": []
                }
                """;
            var error = NativeEditorHostWire.DeserializeResponse(responseJson, expectedType: null).Error;
            Assert.NotNull(error);
            Assert.Equal(kind, error.Kind);
            Assert.Equal($"failed: {wire}", error.Message);
            Assert.Equal(wire, NativeEditorHostWire.WireName(kind));

            var transport = new RecordingTransport { ResponseJson = responseJson };
            using (EditorApi.InstallNativeHost(transport))
            {
                if (kind == EditorHostErrorKind.MissingRoute)
                {
                    var missing = Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.Session);
                    Assert.Equal($"failed: {wire}", missing.Message);
                }
                else
                {
                    var hostError = Assert.Throws<EditorHostException>(() => EditorApplication.Session);
                    Assert.Equal(kind, hostError.Kind);
                    Assert.Equal($"failed: {wire}", hostError.Message);
                }
            }
        }
    }

    [Theory]
    [InlineData("""{"error":null,"message":"","refreshHints":[]}""")]
    [InlineData("""{"value":null,"message":"","refreshHints":[]}""")]
    [InlineData("""{"value":null,"error":null,"refreshHints":[]}""")]
    [InlineData("""{"value":null,"error":null,"message":""}""")]
    [InlineData("""{"value":{"String":"x"},"error":null,"message":"","refresh_hints":[]}""")]
    [InlineData("""{"value":null,"error":null,"message":"","refreshHints":[],"unexpected":true}""")]
    public void NativeEditorHost_RejectsNonCanonicalResponseEnvelopes(string responseJson)
    {
        var response = NativeEditorHostWire.DeserializeResponse(responseJson, expectedType: null);
        var error = Assert.IsType<EditorHostError>(response.Error);

        Assert.Equal(EditorHostErrorKind.HostFailure, error.Kind);
        Assert.Contains("invalid response JSON", error.Message);
    }

    [Fact]
    public void NativeEditorHost_ReturnsNativeImporterDescriptors()
    {
        var transport = new RecordingTransport { ResponseJson = HostSuccessImporterList() };

        using (EditorApi.InstallNativeHost(transport))
        {
            var importers = AssetImporterRegistry.GetImporters();
            var importer = Assert.Single(importers);

            Assert.Equal("copy", importer.Id);
            Assert.Equal("v1", importer.AlgorithmVersion);
            Assert.Equal("acacia-core", importer.Package);
            Assert.Equal(new[] { "txt" }, importer.Extensions);
        }
    }

    [AssetImporter("acacia.test.dotted", Version = 1, Extensions = new[] { ".CSV", "tsv" })]
    internal sealed class DottedTestImporter : AssetImporter
    {
        public override void Import(AssetImportContext context) { }
    }

    [Fact]
    public void AssetImporter_NormalizesOptionalLeadingDot_AndMatchesHostDescriptor()
    {
        var table = EditorDeclarationTable.Read(typeof(EditorApiSurfaceTests).Assembly, null);
        var entry = Assert.Single(table!.Importers, importer => importer.Descriptor.Id == "acacia.test.dotted");
        Assert.Equal(new[] { "csv", "tsv" }, entry.Descriptor.Extensions);
    }

    [Theory]
    [InlineData(null, "acacia-core", "missing string field 'algorithmVersion'")]
    [InlineData("v1", null, "missing string field 'package'")]
    public void NativeEditorHost_RequiresExactNativeImporterDescriptorMetadata(
        string? algorithmVersion,
        string? package,
        string expectedMessage
    )
    {
        var transport = new RecordingTransport { ResponseJson = HostSuccessImporterList(algorithmVersion, package) };

        using (EditorApi.InstallNativeHost(transport))
        {
            var exception = Assert.Throws<InvalidOperationException>(() => AssetImporterRegistry.GetImporters());
            Assert.Contains(expectedMessage, exception.Message);
        }
    }

    [Fact]
    public void NativeEditorHost_MapsWorldNodeReferencesAcrossCalls()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.Session.WorldNodes.GetRootNodes"] = HostSuccessWorldNodes();
        transport.ResponsesByApi["Acacia.Editor.Session.WorldNodes.Rename"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var root = Assert.Single(WorldNodes.GetRootNodes());
            Assert.Equal("Root", root.Name);
            WorldNodes.Rename(root.Node, "Player");
        }

        var renameRequest = Assert.Single(transport.RequestJsons, requestJson =>
            RequestApi(requestJson) == "Acacia.Editor.Session.WorldNodes.Rename"
        );
        using var document = JsonDocument.Parse(renameRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal("world-root", arguments.GetProperty("node").GetString());
        Assert.Equal("Player", arguments.GetProperty("name").GetString());
    }

    [Fact]
    public void NativeEditorHost_MapsWorldDocumentValuesAndArguments()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.Current"] = HostSuccessWorldDocument(
            "assets/worlds/main.acacia",
            "main"
        );
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.Open"] = HostSuccessWorldDocument(
            "assets/worlds/alt.acacia",
            "alt"
        );
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.Path"] = HostSuccessString(
            "assets/worlds/alt.acacia"
        );
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.Name"] = HostSuccessString("alt");
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.IsDirty"] = HostSuccessBool(true);
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.Roots"] = HostSuccessStringList("root", "camera");
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.SaveAs"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.Close"] = HostSuccessNull();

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
            Assert.Equal(new[] { new NodeRef("root"), new NodeRef("camera") }, opened.Roots);

            opened.SaveAs("assets/worlds/saved.acacia");
            opened.Close();
        }

        var openRequest = Assert.Single(transport.RequestJsons, requestJson =>
            RequestApi(requestJson) == "Acacia.Editor.Session.WorldDocument.Open"
        );
        using (var document = JsonDocument.Parse(openRequest))
        {
            var root = document.RootElement;
            Assert.Equal(2, root.EnumerateObject().Count());
            Assert.Equal("assets/worlds/alt.acacia", root.GetProperty("arguments").GetProperty("path").GetString());
        }

        var saveAsRequest = Assert.Single(transport.RequestJsons, requestJson =>
            RequestApi(requestJson) == "Acacia.Editor.Session.WorldDocument.SaveAs"
        );
        using (var document = JsonDocument.Parse(saveAsRequest))
        {
            var root = document.RootElement;
            Assert.Equal(2, root.EnumerateObject().Count());
            var arguments = root.GetProperty("arguments");
            Assert.Equal("assets/worlds/alt.acacia", arguments.GetProperty("id").GetString());
            Assert.Equal("assets/worlds/saved.acacia", arguments.GetProperty("path").GetString());
        }
    }

    [Fact]
    public void NativeEditorHostTransport_LoadsBuiltEditorHostLibrary()
    {
        var libraryPath = Path.Combine(AppContext.BaseDirectory, NativeEditorLibraryFileName());
        Assert.True(File.Exists(libraryPath), $"Native editor library does not exist: {libraryPath}");
        var workerPath = Path.Combine(AppContext.BaseDirectory, NativeImportWorkerFileName());
        Assert.True(File.Exists(workerPath), $"Import worker executable does not exist: {workerPath}");
        var configuredWorkerPath = Environment.GetEnvironmentVariable("ACACIA_IMPORT_FIXTURE_WORKER_PATH");
        Assert.NotNull(configuredWorkerPath);
        Assert.False(
            string.IsNullOrWhiteSpace(configuredWorkerPath),
            "The native test host must inherit ACACIA_IMPORT_FIXTURE_WORKER_PATH."
        );
        Assert.True(
            Path.IsPathFullyQualified(configuredWorkerPath),
            $"Import worker path must be absolute: {configuredWorkerPath}"
        );
        Assert.True(
            File.Exists(configuredWorkerPath),
            $"Configured import worker executable does not exist: {configuredWorkerPath}"
        );
        var workerComparison = OperatingSystem.IsWindows()
            ? StringComparison.OrdinalIgnoreCase
            : StringComparison.Ordinal;
        Assert.True(
            string.Equals(Path.GetFullPath(workerPath), Path.GetFullPath(configuredWorkerPath), workerComparison),
            $"Native host must execute the staged import worker: {configuredWorkerPath}"
        );

        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(libraryPath);
        using var transport = new NativeEditorHostTransport();
        using (EditorApi.InstallNativeHost(transport))
        {
            Assert.Equal(PlayModeState.Edit, EditorApplication.PlayModeState);
            var createdDocument = WorldDocument.New();
            Assert.NotNull(createdDocument);

            var created = WorldNodes.CreateNode(new NodeCreateOptions("Parity Node", NodeDimension.General));
            Selection.Set(created);
            WorldNodes.Rename(created, "Parity Renamed");
            WorldNodes.SetEnabled(created, false);

            var observed = WorldNodes.GetNode(created);
            Assert.Equal(created, observed.Node);
            Assert.Equal("Parity Renamed", observed.Name);
            Assert.Null(observed.Parent);
            Assert.False(observed.IsActive);
            Assert.Equal(created, Selection.Active);
            Assert.Equal(new[] { created }, Selection.Nodes);

            var second = WorldNodes.CreateNode(new NodeCreateOptions("Parity Renamed", NodeDimension.General));
            var nested = WorldNodes.CreateNode(new NodeCreateOptions("Parity Renamed", NodeDimension.General, created));
            var matches = WorldNodes.FindAllByName("Parity Renamed");
            Assert.Equal(new[] { created, nested, second }, matches);
            Assert.Equal(created, WorldNodes.FindByName("Parity Renamed"));
            Assert.Empty(WorldNodes.FindAllByName("Does Not Exist"));
        }
    }

    [Fact]
    public void InspectorScriptArrayAndWorldDocumentWrappersSendExactArguments()
    {
        var transport = new RecordingTransport();
        var node = new NodeRef("node-1");
        var component = ComponentTypes.Camera3D;
        var path = new PropertyPath("waypoints");
        transport.ResponsesByApi["Acacia.Editor.Session.WorldDocument.New"] = """
            {
              "value": { "id": "assets/worlds/custom.acacia", "path": "assets/worlds/custom.acacia", "name": "custom" },
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Session.WorldNodes.FindAllByName"] = """
            {
              "value": ["n1", "n2"],
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.GetAttachableScripts"] = """
            {
              "value": ["Game.Mover", "game::RustMover"],
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.AttachScript"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.DetachScript"] = HostSuccessNull();
        transport.ResponsesByApi["Acacia.Editor.Session.Inspector.ArrayEdit"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var document = WorldDocument.New("assets/worlds/custom.acacia");
            Assert.Equal(new WorldDocumentId("assets/worlds/custom.acacia"), document.Id);
            Assert.Equal(new[] { new NodeRef("n1"), new NodeRef("n2") }, WorldNodes.FindAllByName("Beacon"));
            Assert.Equal(new[] { "Game.Mover", "game::RustMover" }, Inspector.GetAttachableScripts(node));

            Inspector.AttachScript(node, "game::RustMover");
            Inspector.AttachScript<SampleAttachedScript>(node);
            Inspector.DetachScript(node, "game::RustMover");
            Inspector.DetachScript<SampleAttachedScript>(node);
            Inspector.InsertArrayElement(node, component, path);
            Inspector.RemoveArrayElement(node, component, path, 2);
            Inspector.MoveArrayElement(node, component, path, 0, 3);
        }

        var attachRequests = transport
            .RequestJsons.Where(json => RequestApi(json) == "Acacia.Editor.Session.Inspector.AttachScript")
            .ToArray();
        Assert.Equal(2, attachRequests.Length);
        using (var first = JsonDocument.Parse(attachRequests[0]))
            Assert.Equal(
                "game::RustMover",
                first.RootElement.GetProperty("arguments").GetProperty("script").GetString()
            );
        using (var second = JsonDocument.Parse(attachRequests[1]))
            Assert.Equal(
                typeof(SampleAttachedScript).FullName,
                second.RootElement.GetProperty("arguments").GetProperty("script").GetString()
            );

        var detachRequests = transport
            .RequestJsons.Where(json => RequestApi(json) == "Acacia.Editor.Session.Inspector.DetachScript")
            .ToArray();
        Assert.Equal(2, detachRequests.Length);
        using (var second = JsonDocument.Parse(detachRequests[1]))
            Assert.Equal(
                typeof(SampleAttachedScript).FullName,
                second.RootElement.GetProperty("arguments").GetProperty("script").GetString()
            );

        var arrayRequests = transport
            .RequestJsons.Where(json => RequestApi(json) == "Acacia.Editor.Session.Inspector.ArrayEdit")
            .ToArray();
        Assert.Equal(3, arrayRequests.Length);
        using (var insert = JsonDocument.Parse(arrayRequests[0]))
        {
            var args = insert.RootElement.GetProperty("arguments");
            Assert.Equal("insert", args.GetProperty("op").GetString());
            Assert.Equal(
                ComponentTypes.Camera3DKey,
                args.GetProperty("componentType").GetProperty("stableId").GetString()
            );
            Assert.Equal("waypoints", args.GetProperty("path").GetString());
        }
        using (var remove = JsonDocument.Parse(arrayRequests[1]))
        {
            var args = remove.RootElement.GetProperty("arguments");
            Assert.Equal("remove", args.GetProperty("op").GetString());
            Assert.Equal(2, args.GetProperty("index").GetInt32());
        }
        using (var move = JsonDocument.Parse(arrayRequests[2]))
        {
            var args = move.RootElement.GetProperty("arguments");
            Assert.Equal("move", args.GetProperty("op").GetString());
            Assert.Equal(0, args.GetProperty("from").GetInt32());
            Assert.Equal(3, args.GetProperty("to").GetInt32());
        }
    }

    private static string NativeEditorLibraryFileName()
    {
        if (OperatingSystem.IsWindows())
        {
            return "acacia_editor.dll";
        }

        return OperatingSystem.IsMacOS() ? "libacacia_editor.dylib" : "libacacia_editor.so";
    }

    private static string NativeImportWorkerFileName() =>
        OperatingSystem.IsWindows() ? "acacia-import-worker.exe" : "acacia-import-worker";

    [Fact]
    public void PublicStaticEditorFacade_ReportsMissingBridge()
    {
        foreach (var member in StaticEditorFacadeMembers())
        {
            var exception = Record.Exception(member.Invoke);
            var bridgeException =
                exception as EditorBridgeUnavailableException
                ?? (exception as TargetInvocationException)?.InnerException as EditorBridgeUnavailableException;

            Assert.True(
                bridgeException is not null,
                $"Expected a missing bridge for {member.Name}; actual: {exception?.ToString() ?? "no exception"}"
            );
        }
    }

    [Fact]
    public void PublicStaticEditorFacade_IsBridgeCallable()
    {
        var transport = new RecordingTransport();

        using (EditorApi.InstallNativeHost(transport))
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

        Assert.NotEmpty(transport.RequestJsons);
    }

    [Fact]
    public void Registrations_ReachTheSessionsHostOnly()
    {
        var command = new CommandDescriptor("acacia.tests.direct", "Direct", "Tests", "");
        void Register() => EditorCommands.Register(command, _ => { });
        void Subscribe() => EditorEvents.SelectionChanged += _ => { };

        var bridge = new RecordingBridge();
        using (EditorApi.InstallBridge(bridge))
        {
            Assert.Throws<EditorBridgeUnavailableException>(Register);
            Assert.Throws<EditorBridgeUnavailableException>(Subscribe);
        }
        Assert.Empty(bridge.Calls);

        var transport = new RecordingTransport();
        using (EditorApi.InstallNativeHost(transport))
        {
            Exception? elsewhere = null;
            var thread = new Thread(() => elsewhere = Record.Exception(Register));
            thread.Start();
            thread.Join();
            Assert.IsType<EditorBridgeUnavailableException>(elsewhere);

            Register();
            Subscribe();
            Assert.Equal(command, Assert.Single(EditorCommands.GetRegisteredCommands()));
        }
        Assert.Empty(transport.RequestJsons);
    }

    private static IEnumerable<StaticFacadeMember> StaticEditorFacadeMembers()
    {
        var assembly = typeof(EditorApplication).Assembly;
        var types = assembly
            .GetTypes()
            .Where(type =>
                type is { IsClass: true, IsAbstract: true, IsSealed: true, IsPublic: true }
                && type.Namespace?.StartsWith("Acacia.Editor", StringComparison.Ordinal) == true
            );

        foreach (var type in types)
        {
            foreach (var property in type.GetProperties(BindingFlags.Public | BindingFlags.Static))
            {
                if (
                    property.GetIndexParameters().Length != 0
                    || property.GetMethod is null
                    || ShouldSkipStaticFacadeMember(property.GetMethod)
                )
                {
                    continue;
                }

                yield return new StaticFacadeMember($"{type.FullName}.{property.Name}", () => property.GetValue(null));
            }

            foreach (var method in type.GetMethods(BindingFlags.Public | BindingFlags.Static))
            {
                if (ShouldSkipStaticFacadeMember(method))
                {
                    continue;
                }

                yield return new StaticFacadeMember($"{type.FullName}.{method.Name}", () =>
                    method.Invoke(null, method.GetParameters().Select(DefaultArgument).ToArray())
                );
            }
        }
    }

    private static bool ShouldSkipStaticFacadeMember(MethodInfo method)
    {
        return method.IsSpecialName
            || method.ContainsGenericParameters
            || method.GetCustomAttribute<UnmanagedCallersOnlyAttribute>() is not null
            // This bootstrap factory installs a bridge. Its callback and scope
            // contract is exercised by TestEditorTransportTests.
            || method.DeclaringType == typeof(ProjectTestEditorHost)
            // These draw only inside a [DrawGizmo] method, without the bridge;
            // EditorGizmos_DrawOnlyInsideADrawer covers the call outside one.
            || method.DeclaringType == typeof(EditorGizmos)
            // This calls the terrain FFI without the bridge; its argument and
            // edit-mode guards are covered by TerrainEditorTests.
            || method.DeclaringType?.Namespace == "Acacia.Editor.Terrain3D"
            || method.DeclaringType?.Namespace == "Acacia.Editor.Persistence"
            || method.Name == nameof(EditorReflection.IsInspectableComponent);
    }

    private static object? DefaultArgument(ParameterInfo parameter)
    {
        if (parameter.HasDefaultValue)
        {
            return parameter.DefaultValue;
        }

        return parameter.ParameterType.IsValueType ? Activator.CreateInstance(parameter.ParameterType) : null;
    }

    [Fact]
    public void PropertyValue_DoesNotExposeRawObjectPayload()
    {
        var publicProperties = typeof(PropertyValue).GetProperties(BindingFlags.Public | BindingFlags.Instance);

        Assert.DoesNotContain(publicProperties, property => property.PropertyType == typeof(object));
    }

    [Fact]
    public void EditorPlugin_IsReplacedByCodeHooks()
    {
        Assert.Equal(
            AttributeTargets.Class | AttributeTargets.Method,
            typeof(ExecutionOrderAttribute).GetCustomAttribute<AttributeUsageAttribute>()!.ValidOn
        );
    }

    [Fact]
    public void EditorSurface_IncludesBuildLayer()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => BuildPipeline.Clean(new BuildProfileId("desktop-dev")));
    }
}

internal sealed class SampleAttachedScript : AcaciaScript { }
