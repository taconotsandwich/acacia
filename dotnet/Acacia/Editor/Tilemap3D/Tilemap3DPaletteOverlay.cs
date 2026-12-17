using System.Globalization;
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
        _gui.OnAction("tilemap-palette", action =>
        {
            if (ApplyMountAction(action))
                Refresh();
        });
        _gui.OnAction("tile-search", action =>
        {
            if (action.Payload is UIActionPayload.Value { Data: UIValue.Text text })
                _search = text.Value;
            else
                return;
            Refresh();
            if (_mounted && content.Presentation.TryFindElement("tiles", out var tiles))
                content.Presentation.TrySetScrollOffset(tiles, UIPosition2.Pixels(0, 0));
        });
        _gui.OnAction("tile", Select);
        foreach (var mode in Enum.GetValues<Tilemap3DPaintMode>())
            _gui.OnAction("mode-" + mode.ToString().ToLowerInvariant(), action =>
            {
                if (action.Is(UIEventId.Click))
                    Tilemap3DBrush.Current.Mode = mode;
            });
        foreach (var axis in new[] { CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ })
            _gui.OnAction("floor-" + axis, action =>
            {
                if (action.Is(UIEventId.Click))
                    Tilemap3DBrush.Current.FloorAxis = axis;
            });
        _gui.OnAction("floor-level", action =>
        {
            if (
                action.Payload is UIActionPayload.Value { Data: UIValue.Number number }
                && number.Value is >= int.MinValue and < int.MaxValue
            )
                Tilemap3DBrush.Current.FloorLevel = (int)number.Value;
        });
    }

    internal bool IsMounted => _mounted;

    internal bool ApplyMountAction(UIActionEvent action)
    {
        if (action.Is(UIEventId.Mount, UIEventPhase.Start))
        {
            _mounted = true;
            return true;
        }
        else if (action.Is(UIEventId.Mount))
        {
            _mounted = false;
        }
        return false;
    }

    internal static Tilemap3DTile[] Filter(Tilemap3DTile[] tiles, string query) =>
        tiles
            .Where(tile =>
                tile.Name.Contains(query, StringComparison.OrdinalIgnoreCase)
                || tile.Id.ToString(CultureInfo.InvariantCulture).Contains(query, StringComparison.Ordinal)
            )
            .ToArray();

    private void Select(UIActionEvent action)
    {
        if (
            !action.Is(UIEventId.Click)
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
        if (!_mounted || _gui is null)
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
        _gui.Presentation.ReplaceCollection(UICollectionId.FromName("tiles"), rows);
        if (_gui.Presentation.TryFindElement("floor-level", out var floor))
            _gui.Presentation.TrySetValue(floor, brush.FloorLevel);
        foreach (var mode in Enum.GetValues<Tilemap3DPaintMode>())
            if (_gui.Presentation.TryFindElement("mode-" + mode.ToString().ToLowerInvariant(), out var button))
                _gui.Presentation.TrySetClass(button, "selected", brush.Mode == mode);
        foreach (var axis in new[] { CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ })
            if (_gui.Presentation.TryFindElement("floor-" + axis, out var button))
                _gui.Presentation.TrySetClass(button, "selected", brush.FloorAxis == axis);
    }

    private static UICollectionField Field(string name, UIValue value) =>
        new(UICollectionFieldId.FromName(name), value);

    protected override void OnWillBeDestroyed()
    {
        Tilemap3DBrush.Current.Changed -= Refresh;
        Tilemap3DPaintTool.ContentChanged -= Refresh;
        _gui = null;
        _mounted = false;
    }
}
