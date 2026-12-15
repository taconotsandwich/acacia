namespace Acacia.Editor.Windows;

public sealed record MenuItemDescriptor(
    string Path,
    string CommandId,
    int Order);
