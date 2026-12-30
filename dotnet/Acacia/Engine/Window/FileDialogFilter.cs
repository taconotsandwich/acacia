#nullable enable

namespace Acacia.Engine.Window;

/// <summary>
/// A named file type filter offered by a native file dialog.
/// Each entry in <paramref name="Extensions"/> must be given without its leading dot
/// (for example <c>"png"</c>, <c>"txt"</c>); <c>"*"</c> alone matches every file.
/// </summary>
public sealed record FileDialogFilter(string Name, IReadOnlyList<string> Extensions);
