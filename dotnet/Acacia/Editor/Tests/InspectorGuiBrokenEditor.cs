using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class InspectorGuiBrokenEditor : ComponentEditor<InspectorGuiBroken>
{
    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        gui.Load("Editor/Broken.html");
        throw new InvalidOperationException("The broken fixture fails to build its GUI.");
    }
}
