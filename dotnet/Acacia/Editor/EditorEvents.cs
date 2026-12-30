using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Undo;
using Acacia.Editor.World;

namespace Acacia.Editor;

/// <summary>
/// Editor notifications for editor code. Subscribe from an
/// <c>[OnCodeInitializing]</c> hook. The subscriptions belong to the editor
/// session that loaded the code and are dropped when that code unloads, so
/// a handler never runs after a reload and never keeps the unloaded code
/// alive. Handlers run on the editor thread, in the order they subscribed,
/// once the change is complete.
/// </summary>
public static class EditorEvents
{
    /// <summary>Play mode changed to Edit, Playing or Paused.</summary>
    public static event Action<PlayModeState>? PlayModeChanged
    {
        add => Subscribe(EditorEventKind.PlayModeChanged, value);
        remove => Unsubscribe(EditorEventKind.PlayModeChanged, value);
    }

    /// <summary>The world-node selection changed.</summary>
    public static event Action<SelectionChangedEvent>? SelectionChanged
    {
        add => Subscribe(EditorEventKind.SelectionChanged, value);
        remove => Unsubscribe(EditorEventKind.SelectionChanged, value);
    }

    /// <summary>
    /// The open world document changed, reloaded, reverted, was saved under a
    /// different path, or closed. Reloading or reverting the open world raises
    /// an event whose <see cref="WorldChangedEvent.PreviousPath"/> and
    /// <see cref="WorldChangedEvent.CurrentPath"/> are equal.
    /// </summary>
    public static event Action<WorldChangedEvent>? WorldChanged
    {
        add => Subscribe(EditorEventKind.WorldChanged, value);
        remove => Unsubscribe(EditorEventKind.WorldChanged, value);
    }

    /// <summary>
    /// The open world's node hierarchy changed: nodes were added, removed, or
    /// had their name, parent, sibling order, or active flag modified. Component
    /// edits are not reported here; sibling order shifts from inserts or moves
    /// are included.
    /// </summary>
    public static event Action<HierarchyChangedEvent>? HierarchyChanged
    {
        add => Subscribe(EditorEventKind.HierarchyChanged, value);
        remove => Unsubscribe(EditorEventKind.HierarchyChanged, value);
    }

    /// <summary>
    /// The undo history changed: a change was recorded, undone, redone, or
    /// cleared. The payload carries the undo and redo state observed when the
    /// change occurred.
    /// </summary>
    public static event Action<UndoChangedEvent>? UndoChanged
    {
        add => Subscribe(EditorEventKind.UndoChanged, value);
        remove => Unsubscribe(EditorEventKind.UndoChanged, value);
    }

    /// <summary>A player build passed its build preprocessors and started.</summary>
    public static event Action<BuildProfile>? BuildStarted
    {
        add => Subscribe(EditorEventKind.BuildStarted, value);
        remove => Unsubscribe(EditorEventKind.BuildStarted, value);
    }

    /// <summary>A started player build ended, and its build postprocessors ran.</summary>
    public static event Action<BuildReport>? BuildFinished
    {
        add => Subscribe(EditorEventKind.BuildFinished, value);
        remove => Unsubscribe(EditorEventKind.BuildFinished, value);
    }

    /// <summary>An import changed assets, and the asset postprocessors ran.</summary>
    public static event Action<AssetChanges>? AssetsChanged
    {
        add => Subscribe(EditorEventKind.AssetsChanged, value);
        remove => Unsubscribe(EditorEventKind.AssetsChanged, value);
    }

    /// <summary>
    /// A console entry was pushed to the editor Console. Entries written while
    /// running <see cref="ConsoleEntryReceived"/> handlers (whether a handler
    /// writes to the Console or throws) still appear in the Console, but are
    /// not raised back to <see cref="ConsoleEntryReceived"/> handlers. Entries
    /// other code writes in the same tick are still raised.
    /// </summary>
    public static event Action<ConsoleLogEntry>? ConsoleEntryReceived
    {
        add => Subscribe(EditorEventKind.ConsoleEntryReceived, value);
        remove => Unsubscribe(EditorEventKind.ConsoleEntryReceived, value);
    }

    /// <summary>
    /// A completed profiler frame was recorded for the active profiler target
    /// (Editor viewport, Play mode or Remote), even while the Profiler panel
    /// is closed. Subscribing delivers new frames recorded after subscribing,
    /// not the buffered backlog.
    /// </summary>
    public static event Action<ProfilerFrame>? ProfilerFrameReceived
    {
        add => Subscribe(EditorEventKind.ProfilerFrameReceived, value);
        remove => Unsubscribe(EditorEventKind.ProfilerFrameReceived, value);
    }

    // A null handler subscribes and unsubscribes nothing, as on any C# event.
    private static void Subscribe(EditorEventKind kind, Delegate? handler)
    {
        if (handler is not null)
        {
            Host.Subscribe(kind, handler);
        }
    }

    private static void Unsubscribe(EditorEventKind kind, Delegate? handler)
    {
        if (handler is not null)
        {
            Host.Unsubscribe(kind, handler);
        }
    }

    private static ManagedEditorEventHost Host =>
#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
        EditorApi.NativeHost.Events;
#else
        throw new EditorBridgeUnavailableException(
            "The selected managed packages do not include the editor authoring transport."
        );
#endif
}
