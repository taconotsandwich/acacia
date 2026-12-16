using System.Globalization;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Terrain2D;
using Acacia.Engine.UI;

namespace Acacia.Editor.Terrain2D;

[Overlay("acacia.terrain2d.point", Title = "Terrain point", DefaultDisplay = true)]
internal sealed class Terrain2DPointOverlay : EditorOverlay
{
    private static readonly string[] Fields = ["point-x", "point-y", "point-height", "point-variant"];
    private static readonly string[] Modes = ["point-linear", "point-continuous", "point-broken"];
    private readonly Dictionary<string, string> _drafts = new(StringComparer.Ordinal);
    private EditorGui? _gui;
    private Target? _target;
    private bool _mounted;
    private ulong _firstAction;

    private sealed record Target(Terrain2DShapeTool Tool, NodeRef Node, int Index, ShapePoint Point, bool Editable);

    protected override bool Visible
    {
        get
        {
            Refresh();
            return _target is not null;
        }
    }

    protected override void CreatePanelContent(EditorGui content)
    {
        _gui = content;
        content.Load("package://acacia-terrain2d/PointOverlay.html");
        content.OnAction("point-overlay", action =>
        {
            if (action.Is(UIEventId.Mount, UIEventPhase.Start))
            {
                _mounted = true;
                Refresh(force: true);
            }
            else if (action.Is(UIEventId.Mount))
                _mounted = false;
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
        _gui = null;
        _mounted = false;
        _target = null;
        _drafts.Clear();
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
        if (!force && next == _target)
            return;
        _target = next;
        _drafts.Clear();
        if (!_mounted || _gui is null || next is null)
            return;
        try
        {
            var presentation = _gui.Presentation;
            // Actions already retained belong to the previous point/value, so
            // join the stream at its live end.
            _firstAction = EditorActionReads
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
            _mounted = false;
        }
    }

    private void SetText(string id, string value)
    {
        if (_gui!.Presentation.TryFindElement(id, out var element))
            _gui.Presentation.TrySetText(element, value);
    }

    private void SetEnabled(string id, bool enabled)
    {
        if (_gui!.Presentation.TryFindElement(id, out var element))
            _gui.Presentation.TrySetEnabled(element, enabled);
    }

    private Target? CanEdit(UIActionEvent action)
    {
        var previous = _target;
        Refresh();
        if (
            !_mounted
            || _gui is null
            || _target is not { Editable: true } current
            || previous != current
            || action.Sequence < _firstAction
            || !_gui.Presentation.TryFindElement(action.AuthoredId, out var element)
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
            _drafts[action.AuthoredId] = text.Value;
        else if (action.Is(UIEventId.Submit, UIEventPhase.Cancel))
            Refresh(force: true);
        else if (action.Is(UIEventId.Submit) || action.Is(UIEventId.Focus))
        {
            if (
                _drafts.Remove(action.AuthoredId, out var draft)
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
