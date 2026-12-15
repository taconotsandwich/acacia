using System.Globalization;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Terrain2D;
using Acacia.Engine.UI;

namespace Acacia.Editor;

[Overlay("acacia.terrain2d.point", Title = "Terrain point", DefaultDisplay = true)]
internal sealed class Terrain2DPointOverlay : EditorOverlay
{
    private static readonly string[] Fields = ["point-x", "point-y", "point-height", "point-variant"];
    private static readonly string[] Modes = ["point-linear", "point-continuous", "point-broken"];
    private readonly Dictionary<string, string> drafts = new(StringComparer.Ordinal);
    private EditorGui? gui;
    private Target? target;
    private bool mounted;
    private ulong firstAction;

    private sealed record Target(Terrain2DShapeTool Tool, NodeRef Node, int Index, ShapePoint Point, bool Editable);

    protected override bool Visible
    {
        get
        {
            Refresh();
            return target is not null;
        }
    }

    protected override void CreatePanelContent(EditorGui content)
    {
        gui = content;
        content.Load("package://acacia-terrain2d/PointOverlay.html");
        content.OnAction("point-overlay", action =>
        {
            if (action.Is(UIEventId.Mount, UIEventPhase.Start))
            {
                mounted = true;
                Refresh(force: true);
            }
            else if (action.Is(UIEventId.Mount))
                mounted = false;
        });
        foreach (string field in Fields)
            content.OnAction(field, EditField);
        for (int index = 0; index < Modes.Length; index++)
        {
            var mode = (ShapeTangentMode)index;
            content.OnAction(Modes[index], action =>
            {
                if (action.Is(UIEventId.Click) && CanEdit(action) is { } current && current.Point.Mode != mode)
                    Apply(current, current.Tool.PointWithMode(current.Index, mode));
            });
        }
        content.OnAction("point-corner", action =>
        {
            if (
                action.Is(UIEventId.Change)
                && action.Payload is UIActionPayload.Value { Data: UIValue.Boolean value }
                && CanEdit(action) is { } current
            )
                Apply(current, current.Point with { Corner = value.Value });
        });
    }

    protected override void OnWillBeDestroyed()
    {
        gui = null;
        mounted = false;
        target = null;
        drafts.Clear();
    }

    private Target? Capture()
    {
        if (
            Viewport.ActiveTool.Id != "acacia.terrain2d.shape"
            || Terrain2DShapeTool.Active is not { } tool
            || !tool.TryGetSelectedPoint(out var node, out int index, out var point)
        )
            return null;
        return new Target(tool, node, index, point, tool.CanEditPoint);
    }

    private void Refresh(bool force = false)
    {
        var next = Capture();
        if (!force && next == target)
            return;
        target = next;
        drafts.Clear();
        if (!mounted || gui is null || next is null)
            return;
        try
        {
            var presentation = gui.Presentation;
            // Actions already retained belong to the previous point/value, so
            // join the stream at its live end.
            firstAction = EditorActionReads
                .Unread(presentation.ReadActions, null, failure =>
                    EditorReports.Error($"Acacia editor overlay 'acacia.terrain2d.point': {failure}")
                )
                .NextCursor.Value;
            SetText("point-x", next.Point.Position.X.ToString("R", CultureInfo.InvariantCulture));
            SetText("point-y", next.Point.Position.Y.ToString("R", CultureInfo.InvariantCulture));
            SetText("point-height", next.Point.Height.ToString("R", CultureInfo.InvariantCulture));
            SetText("point-variant", next.Point.SpriteVariant.ToString(CultureInfo.InvariantCulture));
            foreach (string field in Fields)
                SetEnabled(field, next.Editable);
            for (int index = 0; index < Modes.Length; index++)
                if (presentation.TryFindElement(Modes[index], out var mode))
                {
                    presentation.TrySetClass(mode, "selected", index == (int)next.Point.Mode);
                    presentation.TrySetEnabled(mode, next.Editable);
                }
            if (presentation.TryFindElement("point-corner", out var corner))
            {
                presentation.TrySetChecked(corner, next.Point.Corner);
                presentation.TrySetEnabled(corner, next.Editable);
            }
        }
        catch (InvalidEntityException)
        {
            // Hiding or closing the viewport can retire its canvas before the
            // next snapshot. Its replacement hydrates from its Mounted action.
            mounted = false;
        }
    }

    private void SetText(string id, string value)
    {
        if (gui!.Presentation.TryFindElement(id, out var element))
            gui.Presentation.TrySetText(element, value);
    }

    private void SetEnabled(string id, bool enabled)
    {
        if (gui!.Presentation.TryFindElement(id, out var element))
            gui.Presentation.TrySetEnabled(element, enabled);
    }

    private Target? CanEdit(UIActionEvent action)
    {
        var previous = target;
        Refresh();
        if (
            !mounted
            || gui is null
            || target is not { Editable: true } current
            || previous != current
            || action.Sequence < firstAction
            || !gui.Presentation.TryFindElement(action.AuthoredId, out var element)
            || element != action.Source
        )
            return null;
        return current;
    }

    private void EditField(UIActionEvent action)
    {
        if (CanEdit(action) is not { } current)
            return;
        if (action.Is(UIEventId.Input) && action.Payload is UIActionPayload.Value { Data: UIValue.Text text })
            drafts[action.AuthoredId] = text.Value;
        else if (action.Is(UIEventId.Submit, UIEventPhase.Cancel))
            Refresh(force: true);
        else if (action.Is(UIEventId.Submit) || action.Is(UIEventId.Focus))
        {
            if (
                drafts.Remove(action.AuthoredId, out var draft)
                && TryEdit(current.Point, action.AuthoredId, draft, out var point)
            )
                Apply(current, point);
            Refresh(force: true);
        }
    }

    private void Apply(Target current, ShapePoint point)
    {
        if (point != current.Point)
            current.Tool.SetSelectedPoint(current.Index, point);
        Refresh(force: true);
    }

    private static bool TryEdit(ShapePoint current, string field, string text, out ShapePoint point)
    {
        point = current;
        if (field == "point-variant")
        {
            if (!int.TryParse(text, NumberStyles.Integer, CultureInfo.InvariantCulture, out int variant))
                return false;
            point = current with { SpriteVariant = variant };
            return true;
        }
        if (
            !float.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out float number)
            || !float.IsFinite(number)
        )
            return false;
        switch (field)
        {
            case "point-x":
                point = current with { Position = current.Position with { X = number } };
                return true;
            case "point-y":
                point = current with { Position = current.Position with { Y = number } };
                return true;
            case "point-height" when number >= 0:
                point = current with { Height = number };
                return true;
            default:
                return false;
        }
    }
}
