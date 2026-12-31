#nullable enable

namespace Acacia.Engine.Window;

/// <summary>
/// Options for opening or saving a file through a native file dialog.
/// Each filter extension in <see cref="Filters"/> must be given without its leading dot;
/// <c>"*"</c> alone matches every file.
/// </summary>
public sealed record FileDialogOptions
{
    /// <summary>Optional dialog title shown by the operating system.</summary>
    public string? Title { get; init; }

    /// <summary>Optional starting directory path.</summary>
    public string? Directory { get; init; }

    /// <summary>Optional default file name.</summary>
    public string? DefaultName { get; init; }

    /// <summary>
    /// Named file type filters. Each extension must be given without its leading dot;
    /// <c>"*"</c> alone matches every file.
    /// </summary>
    public IReadOnlyList<FileDialogFilter> Filters { get; init; } = [];

    /// <summary>Whether an open file dialog allows selecting more than one file.</summary>
    public bool AllowMultiple { get; init; }
}
