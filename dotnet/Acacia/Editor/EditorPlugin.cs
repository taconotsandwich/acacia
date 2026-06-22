using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>Base class for explicit C# editor plugins.</summary>
public abstract class EditorPlugin
{
    public abstract void OnEnable(EditorPluginContext editor);

    public abstract void OnDisable(EditorPluginContext editor);
}

public sealed class EditorPluginContext
{
    internal EditorPluginContext()
    {
        Commands = new EditorCommandRegistry();
        Menus = new EditorMenuRegistry();
        Shortcuts = new EditorShortcutRegistry();
        Windows = new EditorWindowRegistrationRegistry();
        Creation = new EditorCreationRegistry();
        Assets = new EditorAssetRegistry();
        Inspectors = new EditorInspectorRegistry();
        Viewports = new EditorViewportRegistry();
        Build = new EditorBuildRegistry();
        PlayMode = new EditorPlayModeRegistry();
    }

    public EditorCommandRegistry Commands { get; }

    public EditorMenuRegistry Menus { get; }

    public EditorShortcutRegistry Shortcuts { get; }

    public EditorWindowRegistrationRegistry Windows { get; }

    public EditorCreationRegistry Creation { get; }

    public EditorAssetRegistry Assets { get; }

    public EditorInspectorRegistry Inspectors { get; }

    public EditorViewportRegistry Viewports { get; }

    public EditorBuildRegistry Build { get; }

    public EditorPlayModeRegistry PlayMode { get; }
}

public sealed class EditorCommandRegistry
{
    internal EditorCommandRegistry()
    {
    }

    public void Register(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorCommands.Register(descriptor, handler);
}

public sealed class EditorMenuRegistry
{
    internal EditorMenuRegistry()
    {
    }

    public void Add(MenuItemDescriptor descriptor) =>
        EditorCommands.RegisterMenuItem(descriptor);
}

public sealed class EditorShortcutRegistry
{
    internal EditorShortcutRegistry()
    {
    }

    public void Bind(ShortcutBinding shortcut) =>
        EditorCommands.RegisterShortcut(shortcut);
}

public sealed class EditorWindowRegistrationRegistry
{
    internal EditorWindowRegistrationRegistry()
    {
    }

    public void Register<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow =>
        EditorWindowRegistry.Register(descriptor, factory);
}

public sealed class EditorCreationRegistry
{
    internal EditorCreationRegistry()
    {
    }

    public void RegisterNode(NodeCreationDescriptor descriptor) =>
        EditorCreateMenu.Register(descriptor);
}

public sealed class EditorAssetRegistry
{
    internal EditorAssetRegistry()
    {
    }

    public void RegisterAction(AssetActionDescriptor descriptor, Action<AssetActionContext> handler) =>
        AssetActionRegistry.Register(descriptor, handler);

    public void RegisterPreviewProvider<TProvider>(Func<TProvider> factory)
        where TProvider : AssetPreviewProvider =>
        AssetPreviewProviderRegistry.Register(factory);

    public void RegisterImporter<TImporter>(Func<TImporter> factory)
        where TImporter : AssetImporter =>
        AssetImporterRegistry.Register(factory);

    public void RegisterPostprocessor<TPostprocessor>(Func<TPostprocessor> factory)
        where TPostprocessor : AssetPostprocessor =>
        AssetPostprocessorRegistry.Register(factory);
}

public sealed class EditorInspectorRegistry
{
    internal EditorInspectorRegistry()
    {
    }

    public void Register<TEditor>(InspectorEditorDescriptor descriptor, Func<TEditor> factory)
        where TEditor : InspectorEditor =>
        InspectorEditorRegistry.Register(descriptor, factory);
}

public sealed class EditorViewportRegistry
{
    internal EditorViewportRegistry()
    {
    }

    public void RegisterTool(EditorToolDescriptor descriptor) =>
        EditorTools.Register(descriptor);

    public void RegisterOverlay<TOverlay>(EditorOverlayDescriptor descriptor, Func<TOverlay> factory)
        where TOverlay : EditorOverlay =>
        EditorOverlayRegistry.Register(descriptor, factory);

    public void RegisterGizmo<TGizmo>(ComponentTypeRef componentType, Func<TGizmo> factory)
        where TGizmo : EditorGizmo =>
        EditorGizmos.Register(componentType, factory);
}

public sealed class EditorBuildRegistry
{
    internal EditorBuildRegistry()
    {
    }

    public void RegisterProcessor<TProcessor>(Func<TProcessor> factory)
        where TProcessor : BuildProcessor =>
        BuildPipeline.RegisterProcessor(factory);
}

public sealed class EditorPlayModeRegistry
{
    internal EditorPlayModeRegistry()
    {
    }

    public void RegisterStateChanged(Action<PlayModeState> handler) =>
        EditorApplication.PlayModeChanged += handler;

    public void UnregisterStateChanged(Action<PlayModeState> handler) =>
        EditorApplication.PlayModeChanged -= handler;
}
