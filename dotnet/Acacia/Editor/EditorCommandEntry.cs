using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed record EditorCommandEntry(CommandDescriptor Descriptor, Action Run);
