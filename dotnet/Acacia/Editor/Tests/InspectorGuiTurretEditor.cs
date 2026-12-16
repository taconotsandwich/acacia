using Acacia.Editor.Inspection;

namespace Acacia.Editor.Tests;

public sealed class InspectorGuiTurretEditor : ComponentEditor<InspectorGuiTurret>
{
    private int _built;

    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        _built++;
        gui.Load("Editor/Turret.html");
        gui.AddDefaultFields();
    }

    protected override void OnAdded(InspectorTarget<InspectorGuiTurret> target) => target.Set(s => s.Range, _built);
}
