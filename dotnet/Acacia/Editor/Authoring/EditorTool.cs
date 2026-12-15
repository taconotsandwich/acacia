using Acacia.Engine;
using Acacia.Engine.Mathematics;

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
    public virtual bool IsAvailable() => true;

    protected virtual void OnEnable()
    {
    }

    protected virtual void OnActivated()
    {
    }

    /// <summary>
    /// The pointer in the world viewport, with the initiating button on captured drags. Return
    /// <see cref="ToolResponse.Captured"/> on <see cref="ToolPointerPhase.Down"/>
    /// to receive <see cref="ToolPointerPhase.Drag"/> and the release;
    /// <see cref="ToolResponse.Ignored"/> leaves the event to the editor.
    /// </summary>
    protected virtual ToolResponse OnPointer(in ToolPointerEvent e) => ToolResponse.Ignored;

    /// <summary>A key in the focused world viewport. Escape is offered before deactivation.</summary>
    protected virtual ToolResponse OnKey(in ToolKeyEvent e) => ToolResponse.Ignored;

    /// <summary>Draws the tool for the frame the world viewport is about to show.</summary>
    protected virtual void OnDraw(ToolDrawContext draw)
    {
    }

    protected virtual void OnWillBeDeactivated()
    {
    }

    protected virtual void OnDisable()
    {
    }

    internal void Enable() => OnEnable();

    internal void Activated() => OnActivated();

    internal ToolResponse Pointer(in ToolPointerEvent e) => OnPointer(e);

    internal ToolResponse Key(in ToolKeyEvent e) => OnKey(e);

    internal void Draw(ToolDrawContext draw) => OnDraw(draw);

    internal void WillBeDeactivated() => OnWillBeDeactivated();

    internal void Disable() => OnDisable();
}
