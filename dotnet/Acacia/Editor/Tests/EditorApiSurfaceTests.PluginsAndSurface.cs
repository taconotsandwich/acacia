using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.CompilerServices;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void EditorSurface_IncludesDiagnosticsLayer()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorConsole.GetEntries());
    }

    [Fact]
    public void ViewportTool_NamesToolsById()
    {
        Assert.Equal(
            new[] { "select", "move", "rotate", "scale" },
            new[] { ViewportTool.Select, ViewportTool.Move, ViewportTool.Rotate, ViewportTool.Scale }.Select(tool =>
                tool.Id
            )
        );
        Assert.Equal(ViewportTool.Move, new ViewportTool("move"));
        Assert.Equal("acme.paint", new ViewportTool("acme.paint").ToString());
    }

    [Fact]
    public void NativeEditorHost_BacksManagedEditorDeclarations()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport, () => { });
        var commandRan = false;
        AssetActionContext? assetAction = null;

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorCommandRegistry.Register(
                new CommandDescriptor("acacia.tests.command", "Test Command", "Tests", "Runs a test command."),
                _ => commandRan = true
            );
            EditorCommandRegistry.RegisterMenuItem(
                new MenuItemDescriptor("Tests/Test Command", "acacia.tests.command", 10)
            );
            EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("acacia.tests.command", "Ctrl+T"));

            EditorCommandRegistry.Execute("acacia.tests.command");

            Assert.True(commandRan);
            Assert.Equal("acacia.tests.command", Assert.Single(EditorCommandRegistry.GetAll()).Id);
            Assert.Equal("Tests/Test Command", Assert.Single(EditorCommandRegistry.GetAllMenuItems()).Path);
            Assert.Equal("Ctrl+T", Assert.Single(EditorCommandRegistry.GetAllShortcuts()).Shortcut);
            Assert.Equal("acacia.tests.command", Assert.Single(EditorCommandRegistry.Search("test")).Id);

            NodeCreationRegistry.Register(
                new NodeCreationDescriptor(
                    "acacia.tests.create.node2d",
                    "Create/Node2D",
                    "Node2D",
                    NodeDimension.D2,
                    Array.Empty<ComponentTypeRef>(),
                    "rectangle-group",
                    0,
                    PlaceInView: true
                )
            );
            EditorToolRegistry.Register(
                new EditorToolDescriptor(
                    "acacia.tests.tool.paint",
                    "Paint",
                    EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
                    "assets/icons/paint.png",
                    0
                )
            );
            AssetActionRegistry.Register(
                new AssetActionDescriptor(
                    "acacia.tests.asset.inspect-css",
                    "Assets/Inspect CSS",
                    "Inspect CSS",
                    new[] { ".css" },
                    "document-text",
                    0
                ),
                context => assetAction = context
            );
            AssetPreviewProviderRegistry.Register(() => new TestPreviewProvider());
            EditorOverlayRegistry.Register(
                new EditorOverlayDescriptor("acacia.tests.overlay", "Overlay", DefaultDisplay: false),
                () => new TestOverlay()
            );

            var actionContext = new AssetActionContext(
                "acacia.tests.asset.inspect-css",
                AssetId.New(),
                "assets/ui/theme.css",
                new Dictionary<string, string>()
            );
            AssetActionRegistry.Execute(actionContext);

            Assert.Equal("acacia.tests.create.node2d", Assert.Single(NodeCreationRegistry.GetAll()).Id);
            Assert.Equal("acacia.tests.tool.paint", Assert.Single(EditorToolRegistry.GetAll()).Id);
            Assert.Equal("acacia.tests.asset.inspect-css", Assert.Single(AssetActionRegistry.GetAll()).Id);
            Assert.Equal("acacia.tests.preview", Assert.Single(AssetPreviewProviderRegistry.GetAll()).Id);
            Assert.Equal("acacia.tests.overlay", Assert.Single(EditorOverlayRegistry.GetAll()).Id);
            Assert.Equal(actionContext, assetAction);
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void EditorPluginBootstrap_RegistersEngineAssemblyMenuDeclaration()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        var table = EditorDeclarationTable.Read(typeof(EditorDeclarationTable).Assembly, null);
        Assert.NotNull(table);

        const string commandId = "menu:Managed/Show Managed Editor Info";
        var command = Assert.Single(session.Declarations.Commands, command => command.Id == commandId);
        Assert.Equal("Managed", command.Category);
        var menuItem = Assert.Single(session.Declarations.MenuItems, item => item.CommandId == commandId);
        Assert.Equal("Managed/Show Managed Editor Info", menuItem.Path);
        session.Invoke(() => EditorCommandRegistry.Execute(commandId));
    }

    [Fact]
    public void NativeEditorHost_RejectsInvalidManagedEditorDeclarations()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport, () => { });

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorCommandRegistry.Register(
                new CommandDescriptor("acacia.tests.command", "Test Command", "Tests", "Runs a test command."),
                _ => { }
            );

            Assert.Throws<ArgumentException>(() =>
                EditorCommandRegistry.Register(
                    new CommandDescriptor("acacia.tests.command", "Duplicate", "Tests", "Duplicate."),
                    _ => { }
                )
            );
            Assert.Throws<ArgumentException>(() =>
                EditorCommandRegistry.RegisterMenuItem(
                    new MenuItemDescriptor("Tests/Missing", "acacia.tests.missing", 0)
                )
            );
            Assert.Throws<ArgumentException>(() =>
                NodeCreationRegistry.Register(
                    new NodeCreationDescriptor(
                        "acacia.tests.bad-general-placement",
                        "Create/Bad",
                        "Bad",
                        NodeDimension.General,
                        Array.Empty<ComponentTypeRef>(),
                        "document",
                        0,
                        PlaceInView: true
                    )
                )
            );
            Assert.Throws<ArgumentException>(() =>
                NodeCreationRegistry.Register(
                    new NodeCreationDescriptor(
                        "acacia.tests.bad-icon",
                        "Create/Bad Icon",
                        "Bad Icon",
                        NodeDimension.D2,
                        Array.Empty<ComponentTypeRef>(),
                        "not-a-heroicon",
                        0
                    )
                )
            );

            // Hooks register after the old code stopped, so whatever the
            // declaration document could not carry is refused at the call.
            Assert.Throws<ArgumentException>(() =>
                EditorCommandRegistry.Register(
                    new CommandDescriptor("acacia.tests.no-description", "No Description", "Tests", null!),
                    _ => { }
                )
            );
            Assert.Throws<ArgumentException>(() =>
                NodeCreationRegistry.Register(
                    new NodeCreationDescriptor(
                        "acacia.tests.unnamed-component",
                        "Create/Unnamed Component",
                        "Unnamed Component",
                        NodeDimension.D2,
                        new[] { new ComponentTypeRef("Sprite", null!) },
                        "photo",
                        0
                    )
                )
            );
            Assert.Throws<ArgumentException>(() =>
                EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("acacia.tests.untitled", " ", "Tests", DockArea.Right),
                    () => new MountedWindow()
                )
            );
            Assert.Throws<ArgumentException>(() =>
                EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("acacia.tests.uncategorized", "Untitled", null!, DockArea.Right),
                    () => new MountedWindow()
                )
            );
            Assert.Throws<ArgumentException>(() =>
                EditorWindowRegistry.Register(
                    new EditorWindowDescriptor("acacia.tests.nowhere", "Nowhere", "Tests", (DockArea)999),
                    () => new MountedWindow()
                )
            );

            foreach (
                var (id, icon) in new[]
                {
                    ("move", "assets/icons/move.png"),
                    ("universal", "assets/icons/universal.png"),
                    ("rect", "assets/icons/rect.png"),
                    ("acacia.tests.tool.heroicon", "move"),
                    ("acacia.tests.tool.capitalised", "Assets/Icons/Paint.png"),
                    ("acacia.tests.tool.backslash", "assets\\icons\\paint.png"),
                    ("acacia.tests.tool.parent", "assets/../paint.png"),
                }
            )
            {
                Assert.Throws<ArgumentException>(() =>
                    EditorToolRegistry.Register(
                        new EditorToolDescriptor(id, "Bad Tool", EditorTargetDimensions.D2, icon, 0)
                    )
                );
            }
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Theory]
    [InlineData(BuildTarget.MacOS, "MacOS")]
    [InlineData(BuildTarget.IOS, "Ios")]
    [InlineData(BuildTarget.IOSSimulator, "IosSimulator")]
    public void NativeEditorHost_NamesTheBuildTargetAsTheHostDoes(BuildTarget target, string expected)
    {
        var transport = new RecordingTransport();
        var profile = TestBuildProfile() with { Target = target };
        transport.ResponsesByApi[RouteIds.PROJECT_BUILD] = HostSuccessBuildReport(
            profile.Id,
            BuildResultKind.Succeeded,
            "/tmp/acacia-player"
        );
        using (EditorApi.InstallBridge(new EditorHostBridge(new NativeEditorHost(transport, () => { }))))
            BuildPipeline.Build(profile);
        using var document = JsonDocument.Parse(Assert.Single(transport.RequestJsons));
        var sent = document.RootElement.GetProperty("arguments").GetProperty("profile").GetProperty("target");
        Assert.Equal(expected, sent.GetString());
    }

    [Theory]
    [InlineData("false")]
    [InlineData("true")]
    [InlineData("null")]
    public void NativeEditorHost_ForwardsTheBuildRoute(string aotJson)
    {
        var transport = new RecordingTransport();
        var profile = TestBuildProfile() with { Aot = JsonSerializer.Deserialize<bool?>(aotJson) };
        transport.ResponsesByApi[RouteIds.PROJECT_BUILD] = HostSuccessBuildReport(
            profile.Id,
            BuildResultKind.Succeeded,
            "/tmp/acacia-player"
        );

        using (EditorApi.InstallBridge(new EditorHostBridge(new NativeEditorHost(transport, () => { }))))
        {
            var report = BuildPipeline.Build(profile, new BuildOptions { Clean = true, RunAfterBuild = false });

            Assert.Equal(BuildResultKind.Succeeded, report.Result);
            Assert.Equal("/tmp/acacia-player", report.OutputPath);
            Assert.Equal("/tmp/acacia-player/player", report.ExecutablePath);
        }

        var buildRequest = Assert.Single(transport.RequestJsons, requestJson =>
            RequestApi(requestJson) == RouteIds.PROJECT_BUILD
        );
        using var document = JsonDocument.Parse(buildRequest);
        var arguments = document.RootElement.GetProperty("arguments");
        Assert.Equal("desktop-dev", arguments.GetProperty("profile").GetProperty("id").GetString());
        Assert.Equal(aotJson, arguments.GetProperty("profile").GetProperty("aot").GetRawText());
        Assert.Equal("client", arguments.GetProperty("profile").GetProperty("role").GetString());
        Assert.Equal(
            """{"clean":true,"runAfterBuild":false}""",
            JsonSerializer.Serialize(arguments.GetProperty("options"))
        );
    }

    [Theory]
    [InlineData("")]
    [InlineData(" \t")]
    public void StableIdTypes_TakeBlankTextAsNoId(string blank)
    {
        Assert.Equal(default, new ComponentTypeRef(blank, "Blank"));
        Assert.Equal(default, new PropertyPath(blank));
        Assert.Equal(default, new WorldDocumentId(blank));
        Assert.Equal(default, new BuildProfileId(blank));
        Assert.Equal(default, new ViewportId(blank));
        Assert.Equal(default, new NodeRef(blank));
        Assert.True(new NodeRef(blank).IsEmpty);
        Assert.Equal(string.Empty, default(NodeRef).Value);
        Assert.False(new NodeRef("a").IsEmpty);
    }

    [Fact]
    public void ReparentOptions_KeepTheWorldPoseByDefault()
    {
        Assert.Equal(ReparentMode.KeepWorldPose, default(ReparentOptions).Mode);
        Assert.Equal(new ReparentOptions(ReparentMode.KeepWorldPose), default);
        Assert.Equal(ReparentMode.KeepLocalPose, new ReparentOptions(ReparentMode.KeepLocalPose, 2).Mode);
        Assert.Throws<ArgumentOutOfRangeException>(() => new ReparentOptions((ReparentMode)7));
    }

    [Fact]
    public void EditorSurface_IncludesGizmoExtensionPoints()
    {
        Assert.True(typeof(DrawGizmoAttribute).IsSealed);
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

    internal sealed class MountedWindow : EditorWindow
    {
        public bool EnabledCalled { get; private set; }

        public bool CreatedCalled { get; private set; }

        public bool DisabledCalled { get; private set; }

        protected override void OnEnable()
        {
            EnabledCalled = true;
        }

        protected override void CreateGui(EditorGui gui)
        {
            CreatedCalled = true;
        }

        protected override void OnDisable()
        {
            DisabledCalled = true;
        }
    }

    private const string PreviewOpen = """
        {"operation":"assetPreviewOpen","arguments":{"provider":"acacia.tests.preview","request":7,"project":"/project",
        "asset":{"id":"aaaaaaaa-0000-4000-8000-000000000001","path":"assets/a.acaciadata",
        "kind":"acacia.data","dataType":"Swatch","revision":"r"}}}
        """;

    [Fact]
    public void StartupSession_RunsAssetPreviewCallsOnTheRegisteredProvider()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(StartupPlugin).Assembly.Location }
        );

        Assert.Equal(new AssetPreviewReply(7, "ready", "Swatch", "/project"), session.CallAssetPreview(PreviewOpen));
        Assert.Equal(
            new AssetPreviewReply(),
            session.CallAssetPreview(
                """{"operation":"assetPreviewRelease","arguments":{"provider":"acacia.tests.preview","request":7}}"""
            )
        );
    }

    [Fact]
    public void StartupSession_ReportsAssetPreviewFailuresAsTheirMessage()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(StartupPlugin).Assembly.Location }
        );

        Assert.Equal(
            "no decoder",
            session
                .CallAssetPreview(
                    """{"operation":"assetPreviewPoll","arguments":{"provider":"acacia.tests.preview","request":7}}"""
                )
                .Error
        );
        Assert.Contains(
            "acacia.tests.missing",
            session
                .CallAssetPreview(
                    """{"operation":"assetPreviewPoll","arguments":{"provider":"acacia.tests.missing","request":7}}"""
                )
                .Error
        );
        Assert.Contains(
            "assetPreviewUnknown",
            session
                .CallAssetPreview(
                    """{"operation":"assetPreviewUn"""
                        + """known","arguments":{"provider":"acacia.tests.preview","request":7}}"""
                )
                .Error
        );
        Assert.Contains(
            "no project",
            session
                .CallAssetPreview(
                    """{"operation":"assetPreviewOpen","arguments":{"provider":"acacia.tests.preview","request":7}}"""
                )
                .Error
        );
    }

    [Fact]
    public void AssetPreviewProviderRegistry_RejectsABlankDataType()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            Assert.Throws<ArgumentException>(() =>
                AssetPreviewProviderRegistry.Register(() => new BlankDataTypePreviewProvider())
            );
        }
    }

    [Fact]
    public void AssetPreviewProvidersAndActions_UseTheImporterExtensionRule()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            using var preview = AssetPreviewProviderRegistry.Register(() =>
                new ExtensionTestPreviewProvider("acacia.tests.ext.valid", new[] { "swatch", ".SWATCH-1_2" })
            );
            using var action = AssetActionRegistry.Register(
                new AssetActionDescriptor(
                    "acacia.tests.action.valid",
                    "Tests/Valid",
                    "Valid",
                    new[] { "txt", ".JSON-1_0" },
                    "document",
                    0
                ),
                _ => { }
            );

            Assert.Equal(
                new[] { "swatch", ".SWATCH-1_2" },
                Assert.Single(AssetPreviewProviderRegistry.GetAll()).Extensions
            );
            Assert.Equal(new[] { "txt", ".JSON-1_0" }, Assert.Single(AssetActionRegistry.GetAll()).Extensions);

            foreach (string bad in new[] { "", ".", "..png", ".tar.gz", "tar.gz", " .png", ".png " })
            {
                Assert.Throws<ArgumentException>(() =>
                    AssetPreviewProviderRegistry.Register(() =>
                        new ExtensionTestPreviewProvider("acacia.tests.ext.bad", new[] { bad })
                    )
                );
                Assert.Throws<ArgumentException>(() =>
                    AssetActionRegistry.Register(
                        new AssetActionDescriptor(
                            "acacia.tests.action.bad",
                            "Tests/Bad",
                            "Bad",
                            new[] { bad },
                            "document",
                            0
                        ),
                        _ => { }
                    )
                );
            }
        }
    }

    private sealed class ExtensionTestPreviewProvider(string id, IReadOnlyList<string> extensions) : TestPreviewProvider
    {
        protected override AssetPreviewProviderDescriptor Descriptor => new(id, "Extensions", extensions, 0);
    }

    private sealed class BlankDataTypePreviewProvider : TestPreviewProvider
    {
        protected override AssetPreviewProviderDescriptor Descriptor =>
            new("acacia.tests.blank", "Blank", Array.Empty<string>(), 0, new[] { " " });
    }

    internal class TestPreviewProvider : AssetPreviewProvider
    {
        protected override AssetPreviewProviderDescriptor Descriptor =>
            new("acacia.tests.preview", "Test Preview", new[] { ".css" }, 0);

        protected override AssetPreviewAnswer Open(AssetPreviewRequest request) =>
            AssetPreviewAnswer.Ready(request.Request, request.Asset.DataType ?? "untyped", request.Project);

        protected override AssetPreviewAnswer Poll(ulong request) => throw new InvalidOperationException("no decoder");

        protected override void Release(ulong request) { }
    }

    internal sealed class TestOverlay : EditorOverlay { }

    [Fact]
    public void Overlays_registered_after_a_viewport_opens_are_created_for_it()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        var events = new List<string>();
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            host.Overlays.OpenViewport("main");
            Assert.Empty(host.Overlays.Snapshot());

            var handle = EditorOverlayRegistry.Register(
                new EditorOverlayDescriptor("acacia.tests.live-overlay", "Live", DefaultDisplay: true),
                () => new RecordingOverlay(events)
            );

            var live = Assert.Single(host.Overlays.Snapshot());
            Assert.Equal("main", live.Viewport);
            Assert.Equal("acacia.tests.live-overlay", live.Id);
            Assert.Equal("assets/editor/Live.html", live.Document);
            Assert.Equal(new[] { "created:main", "panel:main" }, events);

            var beforeDispose = host.DeclarationRevision;
            handle.Dispose();
            Assert.Equal(beforeDispose + 1, host.DeclarationRevision);
            Assert.Empty(host.Overlays.Snapshot());
            Assert.Empty(EditorOverlayRegistry.GetAll());
            Assert.Equal(new[] { "created:main", "panel:main", "destroyed:main" }, events);

            handle.Dispose();
            Assert.Equal(beforeDispose + 1, host.DeclarationRevision);
        }
    }

    [Fact]
    public void Runtime_Register_handles_unregister_idempotently_and_bump_declaration_revision()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var rev = host.DeclarationRevision;

            var command = EditorCommandRegistry.Register(
                new CommandDescriptor("acacia.tests.live.cmd", "Live Cmd", "Tests", ""),
                _ => { }
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            var menu = EditorCommandRegistry.RegisterMenuItem(
                new MenuItemDescriptor("Tests/Live", "acacia.tests.live.cmd", 0)
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            var shortcut = EditorCommandRegistry.RegisterShortcut(
                new ShortcutBinding("acacia.tests.live.cmd", "Ctrl+Shift+Y")
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            var create = NodeCreationRegistry.Register(
                new NodeCreationDescriptor(
                    "acacia.tests.live.create",
                    "Create/Live",
                    "Live",
                    NodeDimension.General,
                    Array.Empty<ComponentTypeRef>(),
                    "document",
                    0
                )
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            var tool = EditorToolRegistry.Register(
                new EditorToolDescriptor(
                    "acacia.tests.live.tool",
                    "Live Tool",
                    EditorTargetDimensions.D2,
                    "assets/icons/live.png",
                    0
                )
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            var action = AssetActionRegistry.Register(
                new AssetActionDescriptor(
                    "acacia.tests.live.action",
                    "Assets/Live",
                    "Live",
                    new[] { ".txt" },
                    "document",
                    0
                ),
                _ => { }
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            var preview = AssetPreviewProviderRegistry.Register(() => new TestPreviewProvider());
            Assert.Equal(++rev, host.DeclarationRevision);

            MountedWindow? openedWindow = null;
            var window = EditorWindowRegistry.Register(
                new EditorWindowDescriptor("acacia.tests.live.window", "Live Window", "Tests", DockArea.Right),
                () => openedWindow = new MountedWindow()
            );
            Assert.Equal(++rev, host.DeclarationRevision);
            _ = EditorWindows.Open<MountedWindow>();
            Assert.NotNull(openedWindow);
            Assert.Single(EditorWindowRegistry.GetOpenWindows());

            var overlay = EditorOverlayRegistry.Register(
                new EditorOverlayDescriptor("acacia.tests.live.ov", "Live Ov", DefaultDisplay: true),
                () => new TestOverlay()
            );
            Assert.Equal(++rev, host.DeclarationRevision);

            shortcut.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(EditorCommandRegistry.GetAllShortcuts());

            menu.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(EditorCommandRegistry.GetAllMenuItems());

            command.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(EditorCommandRegistry.GetAll());

            // Re-registering the same id works, and disposing the old handle does not remove the new entry.
            using var replacement = EditorCommandRegistry.Register(
                new CommandDescriptor("acacia.tests.live.cmd", "Live Cmd 2", "Tests", ""),
                _ => { }
            );
            Assert.Equal(++rev, host.DeclarationRevision);
            command.Dispose();
            Assert.Equal(rev, host.DeclarationRevision);
            Assert.Equal("Live Cmd 2", Assert.Single(EditorCommandRegistry.GetAll()).DisplayName);

            create.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(NodeCreationRegistry.GetAll());

            tool.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(EditorToolRegistry.GetAll());

            action.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(AssetActionRegistry.GetAll());

            preview.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(AssetPreviewProviderRegistry.GetAll());

            window.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.True(openedWindow!.DisabledCalled);
            Assert.Empty(EditorWindowRegistry.GetOpenWindows());
            Assert.Empty(EditorWindowRegistry.GetAll());

            overlay.Dispose();
            Assert.Equal(++rev, host.DeclarationRevision);
            Assert.Empty(EditorOverlayRegistry.GetAll());
        }
    }

    private sealed class RecordingOverlay(List<string> events) : EditorOverlay
    {
        protected override void OnCreated(Viewport viewport) => events.Add($"created:{viewport.Id.Value}");

        protected override void CreateGui(EditorGui gui)
        {
            events.Add($"panel:{Viewport.Id.Value}");
            gui.Load("assets/editor/Live.html");
        }

        protected override void OnWillBeDestroyed() => events.Add($"destroyed:{Viewport.Id.Value}");
    }
}
