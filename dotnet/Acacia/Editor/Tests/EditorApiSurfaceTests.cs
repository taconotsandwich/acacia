using System.Reflection;
using System.Text.Json;
using Acacia.Editor;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Persistence;
using Acacia.Editor.Reflection;
using Acacia.Editor.Scene;
using Acacia.Editor.UI;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Persistence;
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
        Assert.Throws<EditorBridgeUnavailableException>(() => SceneHierarchy.GetRootNodes());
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
        var roots = Array.Empty<SceneNodeInfo>();
        bridge.ReturnValues["Acacia.Editor.EditorApplication.Session"] = session;
        bridge.ReturnValues["Acacia.Editor.Scene.SceneHierarchy.GetRootNodes"] = roots;
        bridge.ReturnValues["Acacia.Editor.Scene.SceneDocument.Path"] = "assets/scenes/main.acacia";

        using (EditorApi.InstallBridge(bridge))
        {
            Assert.Equal(session, EditorApplication.Session);
            Assert.Same(roots, SceneHierarchy.GetRootNodes());
            Assert.Equal("assets/scenes/main.acacia", new SceneDocument(new SceneDocumentId("main")).Path);
            EditorApplication.EnterPlayMode();
        }

        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.EditorApplication.Session");
        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.Scene.SceneHierarchy.GetRootNodes");
        Assert.Contains(bridge.Calls, call => call.Api == "Acacia.Editor.Scene.SceneDocument.Path");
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
            .Register("Acacia.Editor.Scene.SceneHierarchy.Rename", arguments =>
            {
                receivedArguments = arguments;
            });

        using (EditorApi.InstallBridge(router))
        {
            Assert.Equal(session, EditorApplication.Session);
            EditorApi.Invoke(
                "Acacia.Editor.Scene.SceneHierarchy.Rename",
                EditorApi.Arg("entity", default(EntityRef)),
                EditorApi.Arg("name", "Player"));
        }

        Assert.NotNull(receivedArguments);
        Assert.Equal(default(EntityRef), receivedArguments["entity"]);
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
        var viewportId = new ViewportId("scene");
        var sceneDocumentId = new SceneDocumentId("main");
        var importOptions = new AssetImportOptions(Force: true, ImporterId: "texture");

        using (EditorApi.InstallBridge(bridge))
        {
            SceneHierarchy.Rename(default, "Player");
            new SceneDocument(sceneDocumentId).SaveAs("assets/scenes/alt.acacia");
            new SceneViewport(viewportId).Mode = ViewportMode.Game;
            EditorAssets.Import("assets/hero.png", importOptions);
            BuildPipeline.RegisterProcessor<SampleBuildProcessor>(() => new SampleBuildProcessor());
        }

        var rename = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.Scene.SceneHierarchy.Rename");
        Assert.Equal(default(EntityRef), rename.Arguments["entity"]);
        Assert.Equal("Player", rename.Arguments["name"]);

        var saveAs = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.Scene.SceneDocument.SaveAs");
        Assert.Equal(sceneDocumentId, saveAs.Arguments["id"]);
        Assert.Equal("assets/scenes/alt.acacia", saveAs.Arguments["path"]);

        var setViewportMode = Assert.Single(bridge.Calls, call => call.Api == "Acacia.Editor.Viewports.SceneViewport.Mode");
        Assert.Equal(viewportId, setViewportMode.Arguments["id"]);
        Assert.Equal(ViewportMode.Game, setViewportMode.Arguments["value"]);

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
        host.ReturnValues["Acacia.Editor.EditorApplication.Session"] = session;
        host.ReturnValues["Acacia.Editor.Assets.EditorAssets.Import"] = importedAsset;

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            Assert.Equal(session, EditorApplication.Session);
            SceneHierarchy.Rename(default, "Player");
            Assert.Equal(importedAsset, EditorAssets.Import("assets/hero.png", importOptions));
            EditorUndo.Undo();
            EditorLauncher.OpenProject("/project");
        }

        Assert.Contains(host.Calls, call => call.Api == "Acacia.Editor.EditorApplication.Session");

        var rename = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Scene.SceneHierarchy.Rename");
        Assert.Equal(default(EntityRef), rename.Arguments["entity"]);
        Assert.Equal("Player", rename.Arguments["name"]);

        var import = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Assets.EditorAssets.Import");
        Assert.Equal("assets/hero.png", import.Arguments["path"]);
        Assert.Equal(importOptions, import.Arguments["options"]);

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
    public void NativeEditorHost_MapsSceneEntityReferencesAcrossCalls()
    {
        var transport = new RecordingTransport();
        transport.ResponsesByApi["Acacia.Editor.Scene.SceneHierarchy.GetRootNodes"] =
            HostSuccessSceneNodes();
        transport.ResponsesByApi["Acacia.Editor.Scene.SceneHierarchy.Rename"] = HostSuccessNull();

        using (EditorApi.InstallNativeHost(transport))
        {
            var root = Assert.Single(SceneHierarchy.GetRootNodes());
            Assert.Equal("Root", root.Name);
            SceneHierarchy.Rename(root.Entity, "Player");
        }

        var renameRequest = Assert.Single(
            transport.RequestJsons,
            requestJson => RequestApi(requestJson) == "Acacia.Editor.Scene.SceneHierarchy.Rename");
        using var document = JsonDocument.Parse(renameRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal("scene-root", arguments.GetProperty("entity").GetProperty("String").GetString());
        Assert.Equal("Player", arguments.GetProperty("name").GetProperty("String").GetString());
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
        var methods = typeof(EditorPluginContext).GetMethods(BindingFlags.Public | BindingFlags.Instance);

        Assert.Contains(methods, method => method.Name == "RegisterWindow");
        Assert.Contains(methods, method => method.Name == "RegisterCommand");
        Assert.Contains(methods, method => method.Name == "RegisterMenuItem");
        Assert.Contains(methods, method => method.Name == "RegisterShortcut");
        Assert.Contains(methods, method => method.Name == "RegisterInspector");
        Assert.Contains(methods, method => method.Name == "RegisterImporter");
        Assert.Contains(methods, method => method.Name == "RegisterPostprocessor");
        Assert.Contains(methods, method => method.Name == "RegisterOverlay");
        Assert.Contains(methods, method => method.Name == "RegisterGizmo");
        Assert.Contains(methods, method => method.Name == "RegisterBuildProcessor");
    }

    [Fact]
    public void EditorSurface_IncludesUiAndBuildLayers()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorUiDocuments.OpenDocuments);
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
    public void UiDocuments_CanClearStylesExplicitly()
    {
        var methods = typeof(EditorUiDocuments).GetMethods(BindingFlags.Public | BindingFlags.Static);

        Assert.Contains(methods, method => method.Name == "RemoveStyle");
    }

    [Fact]
    public void StableIdTypes_ExposeEmptySentinels()
    {
        Assert.True(ComponentTypeRef.Empty.IsEmpty);
        Assert.True(PropertyPath.Empty.IsEmpty);
        Assert.True(SceneDocumentId.Empty.IsEmpty);
        Assert.True(BuildProfileId.Empty.IsEmpty);
        Assert.True(ViewportId.Empty.IsEmpty);
        Assert.True(UiDocumentId.Empty.IsEmpty);
    }

    [Fact]
    public void AssetDatabaseSurface_IncludesPathLookupAndRefresh()
    {
        var methods = typeof(EditorAssets).GetMethods(BindingFlags.Public | BindingFlags.Static);

        Assert.Contains(methods, method => method.Name == "GetAssetAtPath");
        Assert.Contains(methods, method => method.Name == "GetPath");
        Assert.Contains(methods, method => method.Name == "Refresh");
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

    private static string HostSuccessSceneNodes() =>
        """
        {
          "value": {
            "List": [
              {
                "Object": {
                  "entity": { "String": "scene-root" },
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
