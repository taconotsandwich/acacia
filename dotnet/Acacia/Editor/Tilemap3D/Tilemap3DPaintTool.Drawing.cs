using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Tilemap3D;

internal sealed partial class Tilemap3DPaintTool
{
    protected override void OnDraw(ToolDrawContext draw)
    {
        if (_data is null || !_invertible)
            return;
        bool pending = !_stroking && (_committedPreview.Count > 0 || _committedBoxPreview is not null);
        var mode =
            _stroking ? _strokeMode
            : pending ? _previewMode
            : Brush.Mode;
        // The cursor in the editor theme's danger color at 0.8 opacity when
        // erasing, otherwise in its accent at 0.65; tile ghosts at 0.3.
        var color = IsErase(mode)
            ? new Color(0xff / 255f, 0x63 / 255f, 0x69 / 255f, 0.8f)
            : new Color(0x6e / 255f, 0x94 / 255f, 0xcc / 255f, 0.65f);
        if (_cursor is { } cell)
        {
            DrawFloor(draw, cell);
            DrawBounds(draw, new BoundsInt(cell, Vector3Int.One), color);
        }
        var cells =
            _stroking ? _stroke
            : pending ? _committedPreview
            : _cursor is { } atCursor ? new HashSet<Vector3Int> { atCursor }
            : new HashSet<Vector3Int>();
        var tile = Tiles.FirstOrDefault(tile =>
            tile.Id
            == (
                _stroking ? _strokeTile
                : pending ? _previewTile
                : Brush.TileId
            )
        );
        var bounds =
            _stroking ? _box
            : pending ? _committedBoxPreview
            : null;
        if (bounds is { } area)
        {
            if (!SmallBox(area) || IsErase(mode) || tile is null)
                DrawBounds(draw, area, color);
            else
                foreach (var at in area.AllPositionsWithin)
                    DrawCell(at);
        }
        else
            foreach (var at in cells)
                DrawCell(at);

        void DrawCell(Vector3Int at)
        {
            if (
                mode is not (Tilemap3DPaintMode.Paint or Tilemap3DPaintMode.BoxFill)
                || tile is null
                || cells.Count > 64
            )
                DrawBounds(draw, new BoundsInt(at, Vector3Int.One), color);
            else
                foreach (var part in tile.Parts)
                    draw.Mesh(
                        new AssetRef<MeshAsset>(AssetId.Parse(part.Mesh)),
                        part.Matrix
                            * (
                                _stroking ? _strokeOrientation
                                : pending ? _previewOrientation
                                : Brush.Orientation
                            ).ToMatrix()
                            * Matrix4x4.CreateTranslation((Vector(at) + _anchor) * _cellSize)
                            * _localToWorld,
                        new Color(color.R, color.G, color.B, 0.3f)
                    );
        }
    }

    private void DrawFloor(ToolDrawContext draw, Vector3Int cursorCell)
    {
        int normal = FloorDimension;
        int first = (normal + 1) % 3;
        int second = (normal + 2) % 3;
        var center = Vector(cursorCell);
        center = Axis(center, normal, Brush.FloorLevel);
        for (int offset = -16; offset <= 16; offset++)
        {
            float alpha = 0.35f * (1f - MathF.Abs(offset) / 17f);
            var tint = new Color(0.5f, 0.65f, 0.8f, alpha);
            var at = Axis(center, first, Component(center, first) + offset);
            FloorLine(at, second);
            at = Axis(center, second, Component(center, second) + offset);
            FloorLine(at, first);
            void FloorLine(Vector3 from, int along) =>
                draw.Line(
                    World(Axis(from, along, Component(from, along) - 16)),
                    World(Axis(from, along, Component(from, along) + 16)),
                    tint,
                    overlay: false
                );
        }
    }

    private void DrawBounds(ToolDrawContext draw, BoundsInt bounds, Color color)
    {
        Vector3 min = Vector(bounds.Min);
        Vector3 max = Vector(bounds.Max);
        for (int axis = 0; axis < 3; axis++)
        for (int corner = 0; corner < 4; corner++)
        {
            int other = (axis + 1) % 3;
            int last = (axis + 2) % 3;
            var from = Axis(
                Axis(min, other, (corner & 1) == 0 ? Component(min, other) : Component(max, other)),
                last,
                (corner & 2) == 0 ? Component(min, last) : Component(max, last)
            );
            draw.Line(World(from), World(Axis(from, axis, Component(max, axis))), color);
        }
    }

    private Vector3 World(Vector3 cell) => Vector3.Transform(cell * _cellSize, _localToWorld);

    private static Vector3 Axis(Vector3 value, int axis, float amount) =>
        axis switch
        {
            0 => value with { X = amount },
            1 => value with { Y = amount },
            _ => value with { Z = amount },
        };
}
