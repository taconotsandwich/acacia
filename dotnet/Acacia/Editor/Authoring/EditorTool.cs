namespace Acacia.Editor.Authoring;

/// <summary>
/// A viewport tool. The editor creates one instance per load of the editor
/// code: <see cref="OnEnable"/> runs after the code loads and
/// <see cref="OnDisable"/> before it unloads. While the tool is active it
/// sees the world viewport's pointer and keys before the editor does, and
/// draws each frame the viewport draws.
/// </summary>
public abstract class EditorTool
{
    /// <summary>Whether the tool can be activated now; checked on activation.</summary>
    protected virtual bool IsAvailable() => true;

    protected virtual void OnEnable() { }

    protected virtual void OnActivated() { }

    /// <summary>
    /// The pointer in the world viewport, with the initiating button on captured drags. Return
    /// <see cref="ToolResponse.Captured"/> on <see cref="ToolPointerPhase.Down"/>
    /// to receive <see cref="ToolPointerPhase.Drag"/> and the release;
    /// <see cref="ToolResponse.Ignored"/> leaves the event to the editor.
    /// A declarative <see cref="ToolHandle"/> under the pointer takes the pointer, so this method
    /// does not see that press, its moves, or its release.
    /// </summary>
    protected virtual ToolResponse OnPointer(in ToolPointerEvent e) => ToolResponse.Ignored;

    /// <summary>
    /// Interaction event for a declarative <see cref="ToolHandle"/> emitted in <see cref="OnDraw"/>.
    /// During a drag, values come strictly from the pre-drag start value and the current pointer, and
    /// scene edits made during the drag collapse into one undo step (or are rolled back on
    /// <see cref="ToolHandlePhase.Cancelled"/> or if this method throws).
    /// </summary>
    protected virtual void OnHandle(in ToolHandleEvent e) { }

    /// <summary>A key in the focused world viewport. Escape is offered before deactivation.</summary>
    protected virtual ToolResponse OnKey(in ToolKeyEvent e) => ToolResponse.Ignored;

    /// <summary>
    /// Draws the tool's shapes and declarative <see cref="ToolHandle"/>s for the frame the world viewport is
    /// about to show.
    /// </summary>
    protected virtual void OnDraw(ToolDrawContext draw) { }

    protected virtual void OnWillBeDeactivated() { }

    protected virtual void OnDisable() { }

    internal bool CallIsAvailable() => IsAvailable();

    internal void Enable() => OnEnable();

    internal void Activated() => OnActivated();

    internal ToolResponse Pointer(in ToolPointerEvent e) => OnPointer(e);

    internal void Handle(in ToolHandleEvent e) => OnHandle(e);

    internal ToolResponse Key(in ToolKeyEvent e) => OnKey(e);

    internal void Draw(ToolDrawContext draw) => OnDraw(draw);

    internal void WillBeDeactivated() => OnWillBeDeactivated();

    internal void Disable() => OnDisable();
}
