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
    public void NativeEditorHost_MapsHeadlessInspectorResponses()
    {
        var transport = new RecordingTransport();
        var component = new ComponentTypeRef("acacia.audio.AudioEmitter", "Audio Emitter");
        transport.ResponsesByApi["Acacia.Editor.Inspection.Inspector.GetComponentSchemas"] =
            InspectorSchemaListJson();
        transport.ResponsesByApi["Acacia.Editor.Inspection.Inspector.GetValue"] =
            PropertyValueJson("Double", "doubleValue", "0.75");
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
                .GetProperty("stableId")
                .GetString());
        Assert.Equal(
            "gain",
            arguments
                .GetProperty("path")
                .GetString());
        Assert.Equal(
            "Double",
            arguments
                .GetProperty("value")
                .GetProperty("kind")
                .GetString());
        Assert.Equal(
            0.5,
            arguments
                .GetProperty("value")
                .GetProperty("doubleValue")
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
                  "refreshHints": []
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

    [Theory]
    [InlineData(null, "missing unsigned integer field 'version'")]
    [InlineData(99, "expected V1")]
    public void NativeEditorHost_RequiresV1NativeImporterDescriptorVersion(
        int? version,
        string expectedMessage)
    {
        var transport = new RecordingTransport
        {
            ResponseJson = HostSuccessImporterList(version),
        };

        using (EditorApi.InstallNativeHost(transport))
        {
            var exception = Assert.Throws<InvalidOperationException>(
                () => AssetImporterRegistry.GetImporters());
            Assert.Contains(expectedMessage, exception.Message);
        }
    }

    [Fact]
    public void NativeEditorHost_RequiresV1ManagedImporterDescriptorVersion()
    {
        using (EditorApi.InstallNativeHost(new RecordingTransport()))
        {
            var exception = Assert.Throws<InvalidOperationException>(
                () => AssetImporterRegistry.Register(() => new UnsupportedVersionManagedImporter()));
            Assert.Contains("expected V1", exception.Message);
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

        var commitRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.Assets.ManagedAssetImporter.Commit");
        using (var document = JsonDocument.Parse(commitRequest))
        {
            Assert.Equal(
                new[] { "outputs" },
                document.RootElement
                    .GetProperty("arguments")
                    .EnumerateObject()
                    .Select(property => property.Name)
                    .Order(StringComparer.Ordinal)
                    .ToArray());
        }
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
        Assert.Equal("world-root", arguments.GetProperty("node").GetString());
        Assert.Equal("Player", arguments.GetProperty("name").GetString());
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
            Assert.Equal(2, root.EnumerateObject().Count());
            Assert.Equal(
                "assets/worlds/alt.acacia",
                root
                    .GetProperty("arguments")
                    .GetProperty("path")
                    .GetString());
        }

        var saveAsRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.World.WorldDocument.SaveAs");
        using (var document = JsonDocument.Parse(saveAsRequest))
        {
            var root = document.RootElement;
            Assert.Equal(2, root.EnumerateObject().Count());
            var arguments = root.GetProperty("arguments");
            Assert.Equal(
                "assets/worlds/alt.acacia",
                arguments.GetProperty("id").GetString());
            Assert.Equal(
                "assets/worlds/saved.acacia",
                arguments.GetProperty("path").GetString());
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

        var projectPath = Path.Combine(
            Path.GetTempPath(),
            $"acacia-editor-native-smoke-{Guid.NewGuid():N}");
        try
        {
            using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(libraryPath);
            using var transport = new NativeEditorHostTransport();
            using (EditorApi.InstallNativeHost(transport))
            {
                Assert.Equal(PlayModeState.Edit, EditorApplication.PlayModeState);
                EditorApi.Invoke(
                    "Acacia.Editor.Launcher.Launcher.CreateProject",
                    EditorApi.Arg("path", projectPath));

                var created = WorldNodes.CreateNode(new NodeCreateOptions(
                    "Parity Node",
                    NodeDimension.General));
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
            }
        }
        finally
        {
            if (Directory.Exists(projectPath))
            {
                Directory.Delete(projectPath, recursive: true);
            }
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
    public void EditorSurface_IncludesBuildLayer()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => BuildPipeline.GetProfiles());
    }
}
