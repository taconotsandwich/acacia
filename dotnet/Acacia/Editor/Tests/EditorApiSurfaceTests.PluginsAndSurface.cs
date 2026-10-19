using System.Reflection;
using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Reflection;
using Acacia.Editor.World;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Xunit;
using EditorLauncher = Acacia.Editor.Launcher.Launcher;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{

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
    public void ViewportTool_NamesToolsById()
    {
        Assert.Equal(
            new[] { "select", "move", "rotate", "scale" },
            new[] { ViewportTool.Select, ViewportTool.Move, ViewportTool.Rotate, ViewportTool.Scale }
                .Select(tool => tool.Id));
        Assert.Equal(ViewportTool.Move, new ViewportTool("move"));
        Assert.Equal("acme.paint", new ViewportTool("acme.paint").ToString());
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
                "acacia.tests.tool.paint",
                "Paint",
                EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
                "assets/icons/paint.png",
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
            Assert.Equal("acacia.tests.tool.paint", Assert.Single(EditorTools.GetRegisteredTools()).Id);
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
        // The built-in tools belong to the editor; only plugins declare tools.
        Assert.Empty(declarations.Tools);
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
        System.Reflection.Assembly? pluginAssembly = null;
        int Counter(Type fixture, string property) =>
            (int)pluginAssembly!.GetType(fixture.FullName!)!.GetProperty(property)!.GetValue(null)!;

        using (var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(StartupPlugin).Assembly.Location }))
        {
            session.Invoke(() =>
            {
                pluginAssembly = BuildPipeline.GetRegisteredProcessors()
                    .Single(type => type.FullName == typeof(SampleBuildProcessor).FullName).Assembly;
                Assert.NotSame(typeof(StartupPlugin).Assembly, pluginAssembly);
                Assert.True(pluginAssembly.IsCollectible);
                Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.EnableCount)));
                Assert.Equal(0, Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCount)));
                Assert.Contains(session.Declarations.Commands, command => command.Id == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.MenuItems, menu => menu.CommandId == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.Shortcuts, shortcut => shortcut.CommandId == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.Windows, window => window.Id == StartupPlugin.WindowId);
                Assert.Contains(session.Declarations.NodeCreations, creation => creation.Id == StartupPlugin.CreateNodeId);
                Assert.Contains(session.Declarations.Tools, tool => tool.Id == StartupPlugin.ToolId);
                Assert.Contains(session.Declarations.AssetActions, action => action.Id == StartupPlugin.AssetActionId);
                Assert.Contains(session.Declarations.AssetPreviewProviders, provider => provider.Id == "acacia.tests.preview");
                Assert.Contains(session.Declarations.Overlays, overlay => overlay.Id == StartupPlugin.OverlayId);
                Assert.Contains(session.Declarations.InspectorEditors, inspector => inspector.Id == StartupPlugin.InspectorId);
                Assert.Contains(
                    session.Declarations.BuildProcessors,
                    processor => processor.TypeName == typeof(SampleBuildProcessor).FullName);

                EditorCommands.Execute(StartupPlugin.CommandId);
                Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.CommandCount)));

                EditorWindowRegistry.Open(StartupPlugin.WindowId);
                Assert.Contains(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());
                EditorWindowRegistry.Close(StartupPlugin.WindowId);
                Assert.DoesNotContain(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());

                InspectorEditorRegistry.Invoke(StartupPlugin.InspectorId, EmptyInspectorContext());
                Assert.Equal(1, Counter(typeof(SampleInspectorEditor), nameof(SampleInspectorEditor.Invocations)));

                var gui = new WorldGuiContext(
                    new Viewport(new ViewportId("test-viewport")),
                    null,
                    Vector2.Zero,
                    IsHotControl: false);

                EditorGizmos.InvokeWorldGUI(StartupPlugin.ComponentType, gui);
                EditorGizmos.InvokeDrawGizmos(StartupPlugin.ComponentType, new Viewport(new ViewportId("test-viewport")));
                Assert.Equal(1, Counter(typeof(TestGizmo), nameof(TestGizmo.WorldGuiCalls)));
                Assert.Equal(1, Counter(typeof(TestGizmo), nameof(TestGizmo.DrawCalls)));

                var profile = TestBuildProfile();
                var report = TestBuildReport(profile.Id);
                BuildPipeline.RunPreprocessProcessors(profile);
                BuildPipeline.RunPostprocessProcessors(report);
                Assert.Equal(1, Counter(typeof(SampleBuildProcessor), nameof(SampleBuildProcessor.PreprocessCalls)));
                Assert.Equal(1, Counter(typeof(SampleBuildProcessor), nameof(SampleBuildProcessor.PostprocessCalls)));
            });
        }

        Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCount)));
        Assert.True(Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCommandCount)) > 0);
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

            // Hooks register after the old code stopped, so whatever the
            // declaration document could not carry is refused at the call.
            Assert.Throws<ArgumentException>(
                () => EditorCommands.Register(
                    new CommandDescriptor("acacia.tests.no-description", "No Description", "Tests", null!),
                    _ => { }));
            Assert.Throws<ArgumentException>(
                () => EditorCreateMenu.Register(new NodeCreationDescriptor(
                    "acacia.tests.unnamed-component",
                    "Create/Unnamed Component",
                    "Unnamed Component",
                    NodeDimension.D2,
                    new[] { new ComponentTypeRef("Sprite", null!) },
                    "photo",
                    0)));
            Assert.Throws<ArgumentException>(
                () => EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("acacia.tests.untitled", " ", "Tests", DockArea.Right),
                    () => new MountedWindow()));
            Assert.Throws<ArgumentException>(
                () => EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("acacia.tests.uncategorized", "Untitled", null!, DockArea.Right),
                    () => new MountedWindow()));
            Assert.Throws<ArgumentException>(
                () => EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("acacia.tests.nowhere", "Nowhere", "Tests", (DockArea)999),
                    () => new MountedWindow()));
            Assert.Throws<ArgumentException>(
                () => InspectorEditorRegistry.Register(
                    new InspectorEditorDescriptor("acacia.tests.unnamed-inspector", new ComponentTypeRef("Sprite", "Sprite"), "", 0),
                    () => new SampleInspectorEditor()));
            Assert.Throws<ArgumentException>(
                () => InspectorEditorRegistry.Register(
                    new InspectorEditorDescriptor("acacia.tests.no-component", default, "No Component", 0),
                    () => new SampleInspectorEditor()));

            foreach (var (id, icon) in new[]
            {
                ("move", "assets/icons/move.png"),
                ("acacia.tests.tool.heroicon", "move"),
                ("acacia.tests.tool.capitalised", "Assets/Icons/Paint.png"),
                ("acacia.tests.tool.backslash", "assets\\icons\\paint.png"),
                ("acacia.tests.tool.parent", "assets/../paint.png"),
            })
            {
                Assert.Throws<ArgumentException>(
                    () => EditorTools.Register(
                        new EditorToolDescriptor(id, "Bad Tool", EditorTargetDimensions.D2, icon, 0)));
            }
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
        transport.ResponsesByApi[EditorRoutes.BUILD_BUILD_PIPELINE_BUILD] =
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
            requestJson => RequestApi(requestJson) == EditorRoutes.BUILD_BUILD_PIPELINE_BUILD);
        using var document = JsonDocument.Parse(buildRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal("desktop-dev", arguments
            .GetProperty("profile")
            .GetProperty("id")
            .GetString());
        Assert.True(arguments
            .GetProperty("options")
            .GetProperty("clean")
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
    public void EditorSurface_IncludesGizmoExtensionPoints()
    {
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

    private sealed class MountedWindow : EditorWindow
    {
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

    // Registers one of every runtime extension from [OnCodeInitializing], the
    // way an editor assembly adds what its attributes cannot declare.
    public static class StartupPlugin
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

        [OnCodeInitializing]
        private static void Initialize()
        {
            EnableCount++;
            EditorCommands.Register(
                new CommandDescriptor(CommandId, "Plugin Command", "Tests", "Runs a plugin command."),
                _ => CommandCount++);
            EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Tests/Plugin Command", CommandId, 10));
            EditorCommands.RegisterShortcut(new ShortcutBinding(CommandId, "Ctrl+Shift+T"));
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor(WindowId, "Plugin Window", "Tests", DockArea.Right),
                () => new MountedWindow());
            EditorCreateMenu.Register(new NodeCreationDescriptor(
                CreateNodeId,
                "Create/Test Plugin Node2D",
                "Test Plugin Node2D",
                NodeDimension.D2,
                Array.Empty<ComponentTypeRef>(),
                "rectangle-group",
                10,
                NodeCreationPlacement.Transform2D));
            EditorTools.Register(new EditorToolDescriptor(
                ToolId,
                "Plugin Paint",
                EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
                "assets/icons/plugin-paint.png",
                10));
            AssetActionRegistry.Register(
                new AssetActionDescriptor(
                    AssetActionId,
                    "Assets/Test Plugin Action",
                    "Test Plugin Action",
                    new[] { ".css" },
                    "document-text",
                    10),
                _ => { });
            AssetPreviewProviderRegistry.Register(() => new TestPreviewProvider());
            InspectorEditorRegistry.Register(
                new InspectorEditorDescriptor(
                    InspectorId,
                    ComponentType,
                    "Startup Plugin Inspector"),
                () => new SampleInspectorEditor());
            EditorOverlayRegistry.Register(
                new EditorOverlayDescriptor(OverlayId, "Plugin Overlay", ViewportMode.World, 10),
                () => new TestOverlay());
            EditorGizmos.Register(ComponentType, () => new TestGizmo());
            BuildPipeline.RegisterProcessor(() => new SampleBuildProcessor());
        }

        [OnCodeDeinitializing]
        private static void Deinitialize()
        {
            DisableCommandCount = EditorCommands.GetRegisteredCommands().Count;
            DisableCount++;
        }
    }
}
