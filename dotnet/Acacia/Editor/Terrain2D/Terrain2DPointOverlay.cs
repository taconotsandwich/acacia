using System.Globalization;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Curves;
using Acacia.Engine.Terrain2D;
using Acacia.Engine.UI;

namespace Acacia.Editor.Terrain2D;

[Overlay("acacia.terrain2d.point", DisplayName = "Terrain point", DefaultDisplay = true)]
internal sealed class Terrain2DPointOverlay : EditorOverlay
{
    private static readonly string[] Fields = ["point-x", "point-y", "point-height", "point-variant"];
    private static readonly (string Id, SplineTangentMode Mode)[] Modes =
    [
        ("point-linear", SplineTangentMode.Linear),
        ("point-continuous", SplineTangentMode.Continuous),
        ("point-broken", SplineTangentMode.Broken),
        ("point-auto", SplineTangentMode.Auto),
    ];
    private readonly Dictionary<string, string> _drafts = new(StringComparer.Ordinal);
    private EditorGui? _gui;
    private Target? _target;
    private bool _mounted;

    private sealed record Target(
        Terrain2DShapeTool Tool,
        NodeRef Node,
        int Index,
        SplinePoint2D Point,
        ShapePointStyle Style,
        bool Editable
    );

    protected override bool Visible
    {
        get
        {
            Refresh();
            return _target is not null;
        }
    }

    protected override void CreateGui(EditorGui content)
    {
        _gui = content;
        content.Load("package://acacia-terrain2d/PointOverlay.html");
        content.Mounted += OnMounted;
        foreach (string field in Fields)
            content.OnAction(field, EditField);
        foreach (var (id, mode) in Modes)
        {
            content.OnAction(id, action =>
            {
                if (action.EventType == "click" && CanEdit(action) is { } current && current.Point.Mode != mode)
                    Apply(current, current.Tool.PointWithMode(current.Index, mode), current.Style);
            });
        }
        content.OnAction("point-corner", action =>
        {
            if (
                action.EventType == "change"
                && action is InputEvent { Value: UIValue.Boolean value }
                && CanEdit(action) is { } current
            )
                Apply(current, current.Point, current.Style with { Corner = value.Value });
        });
    }

    private void OnMounted(EditorDocument _)
    {
        _mounted = true;
        Refresh(force: true);
    }

    protected override void OnWillBeDestroyed()
    {
        if (_gui is not null)
            _gui.Mounted -= OnMounted;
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
            || !tool.TryGetSelectedPoint(out var node, out int index, out var point, out var style)
        )
            return null;
        return new Target(tool, node, index, point, style, tool.CanEditPoint);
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
            var doc = _gui.Document;
            SetText("point-x", next.Point.Position.X.ToString("R", CultureInfo.InvariantCulture));
            SetText("point-y", next.Point.Position.Y.ToString("R", CultureInfo.InvariantCulture));
            SetText("point-height", next.Style.Height.ToString("R", CultureInfo.InvariantCulture));
            SetText("point-variant", next.Style.SpriteVariant.ToString(CultureInfo.InvariantCulture));
            foreach (string field in Fields)
                SetDisabled(field, !next.Editable);
            foreach (var (id, mode) in Modes)
                if (doc.GetElementById(id) is { } button)
                {
                    button.ClassList.Set("selected", mode == next.Point.Mode);
                    button.SetDisabled(!next.Editable);
                }
            if (doc.GetElementById("point-corner") is { } corner)
            {
                corner.SetChecked(next.Style.Corner);
                corner.SetDisabled(!next.Editable);
            }
        }
        catch (UICommandException refused)
            when (refused.Error is UICommandError.UnknownElement or UICommandError.StaleGeneration)
        {
            // Hiding or closing the viewport can retire its canvas before the
            // next snapshot. Its replacement hydrates when Mounted runs.
            _mounted = false;
        }
    }

    private void SetText(string id, string value)
    {
        if (_gui!.Document.GetElementById(id) is { } element)
            element.SetTextContent(value);
    }

    private void SetDisabled(string id, bool disabled)
    {
        if (_gui!.Document.GetElementById(id) is { } element)
            element.SetDisabled(disabled);
    }

    private Target? CanEdit(UIEvent action)
    {
        var previous = _target;
        Refresh();
        if (
            !_mounted
            || _gui is null
            || _target is not { Editable: true } current
            || previous != current
            || _gui.Document.GetElementById(action.AuthoredId) is not { } element
            || element.Entity != action.CurrentTarget.Entity
        )
            return null;
        return current;
    }

    private void EditField(UIEvent action)
    {
        if (CanEdit(action) is not { } current)
            return;
        if (action.EventType == "input" && action is InputEvent { Value: UIValue.Text text })
            _drafts[action.AuthoredId] = text.Value;
        else if (action.EventType == "cancel")
            Refresh(force: true);
        else if (action.EventType is "submit" or "blur")
        {
            if (
                _drafts.Remove(action.AuthoredId, out var draft)
                && TryEdit(current, action.AuthoredId, draft, out var point, out var style)
            )
                Apply(current, point, style);
            Refresh(force: true);
        }
    }

    private void Apply(Target current, SplinePoint2D point, ShapePointStyle style)
    {
        if (point != current.Point || style != current.Style)
            current.Tool.SetSelectedPoint(current.Index, point, style);
        Refresh(force: true);
    }

    private static bool TryEdit(
        Target current,
        string field,
        string text,
        out SplinePoint2D point,
        out ShapePointStyle style
    )
    {
        point = current.Point;
        style = current.Style;
        if (field == "point-variant")
        {
            if (!int.TryParse(text, NumberStyles.Integer, CultureInfo.InvariantCulture, out int variant))
                return false;
            style = current.Style with { SpriteVariant = variant };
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
                point = current.Point with { Position = current.Point.Position with { X = number } };
                return true;
            case "point-y":
                point = current.Point with { Position = current.Point.Position with { Y = number } };
                return true;
            case "point-height" when number >= 0:
                style = current.Style with { Height = number };
                return true;
            default:
                return false;
        }
    }
}
