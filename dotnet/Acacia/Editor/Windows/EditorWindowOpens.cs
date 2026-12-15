namespace Acacia.Editor.Windows;

/// <summary>
/// An asset a window opens: its data type and its file extension, without the
/// dot. When several windows open one asset, the lowest <paramref name="Order"/> opens it.
/// </summary>
public sealed record EditorWindowOpens(string DataType, string Extension, int Order = 0);
