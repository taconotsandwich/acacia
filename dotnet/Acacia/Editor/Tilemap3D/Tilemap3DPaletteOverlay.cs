using System.Globalization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;
using Acacia.Engine.UI;

namespace Acacia.Editor;

[Overlay("acacia.tilemap3d.palette", Title = "Tiles", DefaultDisplay = true)]
public sealed class Tilemap3DPaletteOverlay : EditorOverlay
{
    private EditorGui? gui;
    private bool mounted;
    private string search = string.Empty;
    protected override bool Visible => Tilemap3DPaintTool.Active is not null;

    protected override void OnCreated(Viewport viewport)
    {
        Tilemap3DBrush.Current.Changed += Refresh;
        Tilemap3DPaintTool.ContentChanged += Refresh;
    }

    protected override void CreatePanelContent(EditorGui content)
    {
        gui = content;
        gui.Load("package://acacia-tilemap3d/Palette.html");
        gui.OnAction("tilemap-palette", action =>
        {
            if (ApplyMountAction(action))
                Refresh();
        });
        gui.OnAction("tile-search", action =>
        {
            if (action.Payload is UIActionPayload.Value { Data: UIValue.Text text })
                search = text.Value;
            else
                return;
            Refresh();
            if (mounted && content.Presentation.TryFindElement("tiles", out var tiles))
                content.Presentation.TrySetScrollOffset(tiles, UIPosition2.Pixels(0, 0));
        });
        gui.OnAction("tile", Select);
        foreach (var mode in Enum.GetValues<Tilemap3DPaintMode>())
            gui.OnAction("mode-" + mode.ToString().ToLowerInvariant(), action =>
            {
                if (action.Is(UIEventId.Click))
                    Tilemap3DBrush.Current.Mode = mode;
            });
        foreach (var axis in new[] { CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ })
            gui.OnAction("floor-" + axis, action =>
            {
                if (action.Is(UIEventId.Click))
                    Tilemap3DBrush.Current.FloorAxis = axis;
            });
        gui.OnAction("floor-level", action =>
        {
            if (
                action.Payload is UIActionPayload.Value { Data: UIValue.Number number }
                && number.Value is >= int.MinValue and < int.MaxValue
            )
                Tilemap3DBrush.Current.FloorLevel = (int)number.Value;
        });
    }

    internal bool IsMounted => mounted;

    internal bool ApplyMountAction(UIActionEvent action)
    {
        if (action.Is(UIEventId.Mount, UIEventPhase.Start))
        {
            mounted = true;
            return true;
        }
        else if (action.Is(UIEventId.Mount))
        {
            mounted = false;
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
        gui?.RequestRepaint();
        if (!mounted || gui is null)
            return;
        var brush = Tilemap3DBrush.Current;
        var rows = Filter(Tilemap3DPaintTool.Active?.Tiles ?? [], search)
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
        gui.Presentation.ReplaceCollection(UICollectionId.From("tiles"), rows);
        if (gui.Presentation.TryFindElement("floor-level", out var floor))
            gui.Presentation.TrySetValue(floor, brush.FloorLevel);
        foreach (var mode in Enum.GetValues<Tilemap3DPaintMode>())
            if (gui.Presentation.TryFindElement("mode-" + mode.ToString().ToLowerInvariant(), out var button))
                gui.Presentation.TrySetClass(button, "selected", brush.Mode == mode);
        foreach (var axis in new[] { CellAxis.PositiveX, CellAxis.PositiveY, CellAxis.PositiveZ })
            if (gui.Presentation.TryFindElement("floor-" + axis, out var button))
                gui.Presentation.TrySetClass(button, "selected", brush.FloorAxis == axis);
    }

    private static UICollectionField Field(string name, UIValue value) => new(UICollectionFieldId.From(name), value);

    protected override void OnWillBeDestroyed()
    {
        Tilemap3DBrush.Current.Changed -= Refresh;
        Tilemap3DPaintTool.ContentChanged -= Refresh;
        gui = null;
        mounted = false;
    }
}
