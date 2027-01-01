using Acacia.Editor.Inspection;

namespace Acacia.Editor.Tests;

[CustomFieldDrawer(typeof(BrokenTestAttribute))]
public sealed class BrokenTestDrawer : FieldDrawer
{
    protected override void CreateGui(EditorGui gui, FieldHandle field)
    {
        gui.Load("Editor/Broken.html");
        throw new InvalidOperationException("The broken drawer fails to build its GUI.");
    }
}
