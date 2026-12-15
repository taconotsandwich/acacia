using Acacia.Editor.Windows;
using Acacia.Engine.UI;

namespace Acacia.Editor;

internal sealed record ClosedEditorWindow(string Id, string DeclarationId, EditorWindow Window);
