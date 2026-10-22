using Acacia.Editor;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.UI;

[Overlay("fixture.stats", Title = "Stats", DefaultDisplay = true)]
public sealed class StatsOverlay : EditorOverlay
{
    protected override bool Visible => Selection.Nodes.Count > 0;

    protected override void CreatePanelContent(EditorGui gui)
    {
        gui.Load("assets/editor/Stats.html");
        gui.OnAction("stats-apply", action =>
        {
            if (action.Kind == UiActionKind.Click && gui.Presentation.TryFindElement("stats-status", out var status))
                gui.Presentation.TrySetText(status, "applied");
        });
    }
}
