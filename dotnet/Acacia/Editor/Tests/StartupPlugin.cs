using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Window;

namespace Acacia.Editor.Tests;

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
        EditorCommandRegistry.Register(
            new CommandDescriptor(CommandId, "Plugin Command", "Tests", "Runs a plugin command."),
            _ => CommandCount++
        );
        EditorCommandRegistry.RegisterMenuItem(new MenuItemDescriptor("Tests/Plugin Command", CommandId, 10));
        EditorCommandRegistry.RegisterShortcut(new ShortcutBinding(CommandId, "Ctrl+Shift+T"));
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor(WindowId, "Plugin Window", "Tests", DockArea.Right),
            () => new EditorApiSurfaceTests.MountedWindow()
        );
        NodeCreationRegistry.Register(
            new NodeCreationDescriptor(
                CreateNodeId,
                "Create/Test Plugin Node2D",
                "Test Plugin Node2D",
                NodeDimension.D2,
                Array.Empty<ComponentTypeRef>(),
                "rectangle-group",
                10,
                PlaceInView: true
            )
        );
        EditorToolRegistry.Register(
            new EditorToolDescriptor(
                ToolId,
                "Plugin Paint",
                EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
                "assets/icons/plugin-paint.png",
                10
            )
        );
        AssetActionRegistry.Register(
            new AssetActionDescriptor(
                AssetActionId,
                "Assets/Test Plugin Action",
                "Test Plugin Action",
                new[] { ".css" },
                "document-text",
                10
            ),
            _ => { }
        );
        AssetPreviewProviderRegistry.Register(() => new EditorApiSurfaceTests.TestPreviewProvider());
        EditorOverlayRegistry.Register(
            new EditorOverlayDescriptor(OverlayId, "Plugin Overlay", DefaultDisplay: true),
            () => new EditorApiSurfaceTests.TestOverlay()
        );
    }

    [OnCodeDeinitializing]
    private static void Deinitialize()
    {
        DisableCommandCount = EditorCommandRegistry.GetAll().Count;
        DisableCount++;
    }
}
