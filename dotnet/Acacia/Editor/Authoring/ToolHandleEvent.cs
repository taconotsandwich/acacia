using Acacia.Engine.UI;

namespace Acacia.Editor.Authoring;

/// <summary>
/// Event delivered to <see cref="EditorTool.OnHandle"/> when a declarative <see cref="ToolHandle"/>
/// is dragged, clicked, or cancelled.
/// </summary>
public readonly record struct ToolHandleEvent(
    ulong Id,
    ToolHandlePhase Phase,
    ToolHandleValue Value,
    UIActionModifiers Modifiers
);
