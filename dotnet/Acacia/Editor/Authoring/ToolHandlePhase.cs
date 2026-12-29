namespace Acacia.Editor.Authoring;

/// <summary>
/// Phase of a declarative <see cref="ToolHandle"/> interaction delivered to <see cref="EditorTool.OnHandle"/>.
/// </summary>
public enum ToolHandlePhase
{
    /// <summary>The primary button grabbed the handle and began a drag.</summary>
    Started = 0,

    /// <summary>The dragged handle's value changed from pointer motion.</summary>
    Changed = 1,

    /// <summary>The drag completed normally on pointer release.</summary>
    Ended = 2,

    /// <summary>A button handle was pressed and released inside its hit area.</summary>
    Clicked = 3,

    /// <summary>
    /// The drag was aborted by Escape, lost focus, a tool change (delivered before
    /// <see cref="EditorTool.OnWillBeDeactivated"/>), or the handle disappearing from
    /// <see cref="EditorTool.OnDraw"/> mid-drag. The host undoes scene edits recorded during the drag
    /// (leaving no undo step) and passes the pre-drag start value in <see cref="ToolHandleEvent.Value"/>
    /// so the tool can restore its own fields. On a script reload the old tool is gone and receives no
    /// event, while scene edits are still undone.
    /// </summary>
    Cancelled = 4,
}
