using Acacia.Editor;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.UI;

namespace Game;

public sealed partial class Turret : AcaciaScript
{
    public int Count;
}

public sealed class TurretEditor : ComponentEditor<Turret>
{
    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        gui.Load("assets/editor/Turret.html");
        gui.OnAction("turret-fire", action =>
        {
            if (action.Kind == UiActionKind.Click && gui.Presentation.TryFindElement("turret-status", out var status))
                gui.Presentation.TrySetText(status, "fired");
        });
    }
}
