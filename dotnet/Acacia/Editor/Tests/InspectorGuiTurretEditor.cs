using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class InspectorGuiTurretEditor : ComponentEditor<InspectorGuiTurret>
{
    private int built;

    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        built++;
        gui.Load("Editor/Turret.html");
        gui.AddDefaultFields();
    }

    protected override void OnAdded(InspectorTarget<InspectorGuiTurret> target) =>
        target.Set(s => s.Range, built);
}
