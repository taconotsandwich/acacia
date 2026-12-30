using System.Globalization;
using System.Numerics;
using Acacia.Editor.Viewports;
using Acacia.Engine.UI;

namespace Acacia.Editor.Tilemap;

[Overlay("acacia.tilemap.palette", Title = "Tiles", DefaultDisplay = true)]
internal sealed class TilemapPaletteOverlay : EditorOverlay
{
    private static readonly string[] TransformContainers = ["transform-2d", "transform-3d"];

    private EditorGui? _gui;
    private readonly HashSet<ITilemapPaletteTransformSection> _boundSections = new();
    private bool _mounted;
    private string _search = string.Empty;

    protected override bool Visible => TilemapPaintToolHost.ActiveSource is not null;

    protected override void OnCreated(Viewport viewport)
    {
        TilemapBrush.Current.Changed += Refresh;
        TilemapPaintToolHost.ContentChanged += Refresh;
    }

    protected override void CreatePanelContent(EditorGui content)
    {
        _gui = content;
        _gui.Load("package://acacia-tilemap-editor/Palette.html");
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
        foreach (var mode in Enum.GetValues<TilemapPaintMode>())
            _gui.OnAction("mode-" + mode.ToString().ToLowerInvariant(), action =>
            {
                if (action.EventType == "click")
                    TilemapBrush.Current.Mode = mode;
            });
        _boundSections.Clear();
        foreach (var section in TilemapPaintToolHost.Sections)
            BindSection(section);
    }

    private void BindSection(ITilemapPaletteTransformSection section)
    {
        if (_gui is not null && _boundSections.Add(section))
            section.Bind(_gui);
    }

    internal bool IsMounted => _mounted;

    internal void OnMounted(EditorDocument _)
    {
        _mounted = true;
        Refresh();
    }

    internal static TilemapPaletteTile[] Filter(IReadOnlyList<TilemapPaletteTile> tiles, string query) =>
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
            || TilemapPaintToolHost.ActiveSource is not { } source
            || !source.PaletteTiles.Any(tile => tile.Id == key.Integer)
        )
            return;
        TilemapBrush.Current.TileId = (int)key.Integer;
        source.ActivateFromPalette();
    }

    private void Refresh()
    {
        _gui?.RequestRepaint();
        if (!_mounted || _gui is null || !_gui.IsMounted)
            return;
        var brush = TilemapBrush.Current;
        var source = TilemapPaintToolHost.ActiveSource;
        var rows = Filter(source?.PaletteTiles ?? [], _search)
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
        foreach (var mode in Enum.GetValues<TilemapPaintMode>())
            if (doc.GetElementById("mode-" + mode.ToString().ToLowerInvariant()) is { } button)
                button.ClassList.Set("selected", brush.Mode == mode);
        string? activeDimension = source?.Dimension;
        foreach (string containerId in TransformContainers)
            if (doc.GetElementById(containerId) is { } container)
                container.ClassList.Set("hidden", true);
        foreach (var section in TilemapPaintToolHost.Sections)
        {
            BindSection(section);
            bool active = string.Equals(section.Dimension, activeDimension, StringComparison.Ordinal);
            if (doc.GetElementById(section.ContainerId) is { } container)
                container.ClassList.Set("hidden", !active);
            if (active)
                section.Refresh(doc);
        }
    }

    private static UICollectionField Field(string name, UIValue value) =>
        new(UICollectionFieldId.FromName(name), value);

    protected override void OnWillBeDestroyed()
    {
        TilemapBrush.Current.Changed -= Refresh;
        TilemapPaintToolHost.ContentChanged -= Refresh;
        if (_gui is not null)
            _gui.Mounted -= OnMounted;
        _gui = null;
        _boundSections.Clear();
        _mounted = false;
    }
}
