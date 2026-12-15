using System.Text;
using Acacia.Engine;
using WindowState = Acacia.Editor.EditorPluginBootstrap.EditorWindowState;

namespace Acacia.Editor;

internal sealed record EditorWindowStateLocation(string ProjectIdentity, string File, bool IgnoreSavedState = false);
