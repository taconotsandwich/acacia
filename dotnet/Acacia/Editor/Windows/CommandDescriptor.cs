namespace Acacia.Editor.Windows;

public sealed record CommandDescriptor(
    string Id,
    string DisplayName,
    string Category,
    string Description);
