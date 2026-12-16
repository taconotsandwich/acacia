using Acacia.Editor.Inspection;

namespace Acacia.Editor.Tests;

public sealed class InspectorGuiBrokenEditor : ComponentEditor<InspectorGuiBroken>
{
    protected override void CreateInspectorGui(InspectorGui gui)
    {
        gui.Load("Editor/Broken.html");
        throw new InvalidOperationException("The broken fixture fails to build its GUI.");
    }
}
