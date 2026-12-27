using System.Globalization;
using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine.Tilemap3D;
using Acacia.Engine.UI;

namespace Acacia.Editor.Tilemap3D;

[Overlay("acacia.tilemap3d.palette", Title = "Tiles", DefaultDisplay = true)]
internal sealed class Tilemap3DPaletteOverlay : EditorOverlay
{
    private EditorGui? _gui;
    private bool _mounted;
    private string _search = string.Empty;
    protected override bool Visible => Tilemap3DPaintTool.Active is not null;

    protected override void OnCreated(Viewport viewport)
    {
        Tilemap3DBrush.Current.Changed += Refresh;
        Tilemap3DPaintTool.ContentChanged += Refresh;
    }

    protected override void CreatePanelContent(EditorGui content)
    {
        _gui = content;
        _gui.Load("package://acacia-tilemap3d/Palette.html");
        _gui.Mounted += OnMounted;
        _gui.OnAction("tile-search", action =>
        {
            if (action is InputEvent { Value: UIValue.Text text })
                _search = text.Value;
            else
                return;
            Refresh();
            if (_mounted && content.Document.GetElementById("tiles") is { } tiles)
                tiles.SetScrollOffset(Vector2.Zero);
        });
        _gui.OnAction("tile", Select);
        foreach (var mode in Enum.GetValues<Tilemap3DPaintMode>())
            _gui.OnAction("mode-" + mode.ToString().ToLowerInvariant(), action =>
            {
                if (action.EventType == "click")
                    Tilemap3DBrush.Current.Mode = mode;
            });
        foreach (var axis in new[] { CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ })
            _gui.OnAction("floor-" + axis, action =>
            {
                if (action.EventType == "click")
                    Tilemap3DBrush.Current.FloorAxis = axis;
            });
        _gui.OnAction("floor-level", action =>
        {
            if (
                action is InputEvent { Value: UIValue.Number number }
                && number.Value is >= int.MinValue and < int.MaxValue
            )
                Tilemap3DBrush.Current.FloorLevel = (int)number.Value;
        });
    }

    internal bool IsMounted => _mounted;

    internal void OnMounted(EditorDocument _)
    {
        _mounted = true;
        Refresh();
    }

    internal static Tilemap3DTile[] Filter(Tilemap3DTile[] tiles, string query) =>
        tiles
            .Where(tile =>
                tile.Name.Contains(query, StringComparison.OrdinalIgnoreCase)
                || tile.Id.ToString(CultureInfo.InvariantCulture).Contains(query, StringComparison.Ordinal)
            )
            .ToArray();

    private void Select(UIEvent action)
    {
        if (
            action.EventType != "click"
            || action.CollectionKey is not { Kind: UICollectionKeyKind.Integer } key
            || key.Integer is < 0 or > int.MaxValue
            || Tilemap3DPaintTool.Active is not { } tool
            || !tool.Tiles.Any(tile => tile.Id == key.Integer)
        )
            return;
        Tilemap3DBrush.Current.TileId = (int)key.Integer;
        EditorTools.SetActive<Tilemap3DPaintTool>();
    }

    private void Refresh()
    {
        _gui?.RequestRepaint();
        if (!_mounted || _gui is null || !_gui.IsMounted)
            return;
        var brush = Tilemap3DBrush.Current;
        var rows = Filter(Tilemap3DPaintTool.Active?.Tiles ?? [], _search)
            .Select(tile => new UICollectionRecord(
                new(UICollectionKeyKind.Integer, tile.Id, string.Empty),
                [
                    Field("name", new UIValue.Text(tile.Name)),
                    Field("selected", new UIValue.Text(tile.Id == brush.TileId ? "selected" : string.Empty)),
                    Field("preview", new UIValue.AssetId(tile.Preview)),
                    Field("has-preview", new UIValue.Boolean(tile.Preview != Guid.Empty)),
                ]
            ))
            .ToArray();
        var doc = _gui.Document;
        doc.ReplaceCollection(UICollectionId.FromName("tiles"), rows);
        if (doc.GetElementById("floor-level") is { } floor)
            floor.SetValueAsNumber(brush.FloorLevel);
        foreach (var mode in Enum.GetValues<Tilemap3DPaintMode>())
            if (doc.GetElementById("mode-" + mode.ToString().ToLowerInvariant()) is { } button)
                button.ClassList.Set("selected", brush.Mode == mode);
        foreach (var axis in new[] { CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ })
            if (doc.GetElementById("floor-" + axis) is { } button)
                button.ClassList.Set("selected", brush.FloorAxis == axis);
    }

    private static UICollectionField Field(string name, UIValue value) =>
        new(UICollectionFieldId.FromName(name), value);

    protected override void OnWillBeDestroyed()
    {
        Tilemap3DBrush.Current.Changed -= Refresh;
        Tilemap3DPaintTool.ContentChanged -= Refresh;
        if (_gui is not null)
            _gui.Mounted -= OnMounted;
        _gui = null;
        _mounted = false;
    }
}
