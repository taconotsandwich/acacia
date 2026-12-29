namespace Acacia.Editor;

/// <summary>What an open editor window presents, its repaint count and its runtime title and size bounds.</summary>
internal sealed record EditorWindowContent(
    string DeclarationId,
    string? Document,
    ulong Repaints,
    ulong Instance,
    string Title,
    float[]? MinSize,
    float?[]? MaxSize
);
