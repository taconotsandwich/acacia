using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

[CustomFieldDrawer(typeof(BrokenTestAttribute))]
public sealed class BrokenTestDrawer : FieldDrawer
{
    public override void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
        gui.Load("Editor/Broken.html");
        throw new InvalidOperationException("The broken drawer fails to build its GUI.");
    }
}
