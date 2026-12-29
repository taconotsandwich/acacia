using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Tilemap;

internal abstract class TilemapPaintTool<TCell, TBounds, TTransform> : EditorTool, ITilemapPaletteSource
    where TCell : struct
    where TBounds : struct
{
    private bool _committing;
    private NodeRef? _node;
    private Ray? _lastRay;

    protected TilemapBrush Brush => TilemapBrush.Current;
    protected TilemapStroke<TCell, TBounds, TTransform> Stroke { get; } = new();
    protected NodeRef? TargetNode => _node;
    protected AssetId DataId { get; set; }
    protected TCell? Cursor { get; set; }
    protected Ray? LastRay => _lastRay;
    protected bool IsActiveTool => ReferenceEquals(TilemapPaintToolHost.ActiveSource, this);

    public abstract string Dimension { get; }
    public abstract IReadOnlyList<TilemapPaletteTile> PaletteTiles { get; }
    public abstract void ActivateFromPalette();

    protected abstract bool CanInteract { get; }
    protected abstract bool HasTile(int tileId);
    protected abstract TTransform CaptureTransform();
    protected abstract void ReleaseDimensionData();
    protected abstract void ReloadTarget(NodeRef target);
    protected abstract TCell? TryTarget(Ray ray, TilemapPaintMode mode);
    protected abstract void PickCell(TCell cell);
    protected abstract TBounds? BeginBoxBounds(TCell cell);
    protected abstract void UpdateBox(in ToolPointerEvent pointer);
    protected abstract bool ApplyStroke(NodeRef target);

    protected virtual ToolResponse OnDimensionKey(in ToolKeyEvent e) => ToolResponse.Ignored;

    protected override void OnActivated()
    {
        _node = Selection.Active;
        Reload();
        TilemapPaintToolHost.SetActive(this);
        EditorEvents.SelectionChanged += OnSelectionChanged;
        EditorEvents.UndoChanged += Reload;
        EditorEvents.HierarchyChanged += Reload;
        EditorEvents.WorldChanged += OnWorldChanged;
        EditorEvents.AssetsChanged += OnAssetsChanged;
        Brush.Changed += OnBrushChanged;
    }

    protected override void OnWillBeDeactivated()
    {
        Stroke.Cancel();
        EditorEvents.SelectionChanged -= OnSelectionChanged;
        EditorEvents.UndoChanged -= Reload;
        EditorEvents.HierarchyChanged -= Reload;
        EditorEvents.WorldChanged -= OnWorldChanged;
        EditorEvents.AssetsChanged -= OnAssetsChanged;
        Brush.Changed -= OnBrushChanged;
        _lastRay = null;
        Stroke.ClearCommittedPreview();
        ReleaseDimensionData();
        _node = null;
        TilemapPaintToolHost.ClearActive(this);
    }

    protected override void OnDisable() => ReleaseDimensionData();

    protected void Retarget() => Cursor = _lastRay is { } ray && CanInteract ? TryTarget(ray, Brush.Mode) : null;

    protected static string ResolveNewDataPath(string dimension, string name)
    {
        string stem = string.Concat(
                name.Select(character => char.IsLetterOrDigit(character) || character is '-' or '_' ? character : '-')
            )
            .Trim('-');
        if (stem.Length == 0)
            stem = "Tilemap";
        return EditorApi.Invoke<string>(
            RouteIds.EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH,
            EditorApi.Arg("dimension", dimension),
            EditorApi.Arg("stem", stem)
        );
    }

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (!CanInteract)
            return ToolResponse.Ignored;
        _lastRay = e.Ray;
        var mode = Stroke.IsActive ? Stroke.Mode : TilemapStroke.EffectiveMode(Brush.Mode, e.Button);
        Cursor = TryTarget(e.Ray, mode);
        if (e.Phase == ToolPointerPhase.Move)
            return ToolResponse.Handled;
        if (e.Phase == ToolPointerPhase.Down)
        {
            if (e.Button is not (ToolPointerButton.Primary or ToolPointerButton.Secondary) || Cursor is null)
                return ToolResponse.Ignored;
            if (mode == TilemapPaintMode.Pick)
            {
                PickCell(Cursor.Value);
                return ToolResponse.Handled;
            }
            if (mode == TilemapPaintMode.AutoTile)
                return ToolResponse.Handled;
            if (!TilemapStroke.IsErase(mode) && !HasTile(Brush.TileId))
                return ToolResponse.Handled;
            TBounds? initialBox = TilemapStroke.IsBox(mode) ? BeginBoxBounds(Cursor.Value) : null;
            if (TilemapStroke.IsBox(mode) && initialBox is null)
                return ToolResponse.Ignored;
            Stroke.Begin(
                mode,
                Brush.TileId,
                Brush.AutoTileSet,
                Brush.AutoTileTerrain,
                CaptureTransform(),
                Cursor.Value,
                initialBox
            );
            return ToolResponse.Captured;
        }
        if (!Stroke.IsActive)
            return ToolResponse.Handled;
        if (TilemapStroke.IsBox(Stroke.Mode))
            UpdateBox(e);
        else if (Cursor is { } cell)
            Stroke.AddCell(cell);
        if (e.Phase == ToolPointerPhase.Up)
            Commit();
        return ToolResponse.Handled;
    }

    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        if (!e.Pressed || !IsActiveTool)
            return ToolResponse.Ignored;
        switch (e.Key)
        {
            case Acacia.Engine.Input.Key.Digit1:
                Brush.Mode = TilemapPaintMode.Paint;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.Digit2:
                Brush.Mode = TilemapPaintMode.Erase;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.Digit3:
                Brush.Mode = TilemapPaintMode.Pick;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.Digit4:
                Brush.Mode = TilemapPaintMode.BoxFill;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.Digit5:
                Brush.Mode = TilemapPaintMode.BoxErase;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.Digit6:
                Brush.Mode = TilemapPaintMode.AutoTile;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.Escape:
                Stroke.Cancel();
                return ToolResponse.Handled;
            default:
                return OnDimensionKey(e);
        }
    }

    private void OnSelectionChanged(SelectionChangedEvent _)
    {
        Stroke.Cancel();
        _node = Selection.Active;
        Reload();
    }

    private void OnWorldChanged(string _)
    {
        Stroke.Cancel();
        _node = Selection.Active;
        Reload();
    }

    private void OnAssetsChanged(AssetChanges _) => Reload();

    private void OnBrushChanged()
    {
        Stroke.Cancel();
        Retarget();
    }

    private void Reload()
    {
        if (_committing)
            return;
        Stroke.ClearCommittedPreview();
        Stroke.Cancel();
        ReleaseDimensionData();
        if (_node is not { } target || !IsAvailable())
            return;
        ReloadTarget(target);
        Retarget();
        TilemapPaintToolHost.NotifyContentChanged();
    }

    private void Commit()
    {
        if (!Stroke.IsActive || (Stroke.Cells.Count == 0 && Stroke.BoxBounds is null) || _node is not { } target)
        {
            Stroke.Cancel();
            return;
        }
        _committing = true;
        try
        {
            if (ApplyStroke(target))
                Stroke.RecordCommitted();
        }
        finally
        {
            _committing = false;
            Stroke.Cancel();
        }
    }
}
