namespace Acacia.Editor.Undo;

/// <summary>
/// Describes the undo and redo state observed when the undo history changed.
/// </summary>
public sealed record UndoChangedEvent(bool CanUndo, bool CanRedo, string? NextUndoLabel, string? NextRedoLabel);
