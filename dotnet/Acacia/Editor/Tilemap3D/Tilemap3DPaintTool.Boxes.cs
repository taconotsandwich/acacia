using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Tilemap3D;

internal sealed partial class Tilemap3DPaintTool
{
    private BoundsInt? _box;
    private BoundsInt? _committedBoxPreview;
    private Vector3Int _boxOrigin;
    private Vector3Int _boxCorner;
    private int _boxPlane;

    private static bool IsBox(Tilemap3DPaintMode mode) =>
        mode is Tilemap3DPaintMode.BoxFill or Tilemap3DPaintMode.BoxErase;

    private static bool IsErase(Tilemap3DPaintMode mode) =>
        mode is Tilemap3DPaintMode.Erase or Tilemap3DPaintMode.BoxErase;

    private void BeginBox(Vector3Int cell)
    {
        _boxOrigin = _boxCorner = cell;
        _boxPlane = Coordinate(cell, FloorDimension);
        _box = new BoundsInt(cell, Vector3Int.One);
    }

    private void UpdateBox(in ToolPointerEvent pointer)
    {
        Vector3Int? next;
        if (pointer.Modifiers.HasFlag(ToolModifiers.Shift))
            next = ExtendBoxAxis(pointer.Ray);
        else
        {
            var origin = Vector3.Transform(pointer.Ray.Origin, _worldToLocal);
            var direction = Vector3.TransformNormal(pointer.Ray.Direction, _worldToLocal);
            next = Floor(origin, direction, _boxPlane);
            if (next is { } cell)
                next = WithCoordinate(cell, FloorDimension, Coordinate(_boxCorner, FloorDimension));
        }
        if (next is not { } corner)
            return;
        var min = Vector3Int.Min(_boxOrigin, corner);
        var max = Vector3Int.Max(_boxOrigin, corner);
        long x = (long)max.X - min.X + 1;
        long y = (long)max.Y - min.Y + 1;
        long z = (long)max.Z - min.Z + 1;
        if (
            x > int.MaxValue
            || y > int.MaxValue
            || z > int.MaxValue
            || max.X == int.MaxValue
            || max.Y == int.MaxValue
            || max.Z == int.MaxValue
        )
            return;
        _box = new BoundsInt(min, new((int)x, (int)y, (int)z));
        _boxCorner = corner;
        _cursor = corner;
    }

    private Vector3Int? ExtendBoxAxis(Ray ray)
    {
        int axis = FloorDimension;
        Vector3 origin = World(Vector(_boxCorner) + new Vector3(0.5f));
        Vector3 along = Vector3.TransformNormal(Axis(Vector3.Zero, axis, 1) * _cellSize, _localToWorld);
        Vector3 relative = ray.Origin - origin;
        float aa = Vector3.Dot(along, along);
        float dd = Vector3.Dot(ray.Direction, ray.Direction);
        float ad = Vector3.Dot(along, ray.Direction);
        float aw = Vector3.Dot(along, relative);
        float dw = Vector3.Dot(ray.Direction, relative);
        float denominator = aa * dd - ad * ad;
        if (!float.IsFinite(denominator) || denominator <= aa * dd * 0.000001f)
            return null;
        float distance = (ad * aw - aa * dw) / denominator;
        float coordinate = Coordinate(_boxCorner, axis) + 0.5f + (aw * dd - ad * dw) / denominator;
        if (
            !float.IsFinite(coordinate)
            || !float.IsFinite(distance)
            || distance < 0
            || coordinate <= int.MinValue
            || coordinate >= int.MaxValue - 1f
        )
            return null;
        return WithCoordinate(_boxCorner, axis, (int)MathF.Floor(coordinate));
    }

    private static int Coordinate(Vector3Int value, int axis) =>
        axis == 0 ? value.X
        : axis == 1 ? value.Y
        : value.Z;

    private static Vector3Int WithCoordinate(Vector3Int value, int axis, int coordinate) =>
        axis switch
        {
            0 => new(coordinate, value.Y, value.Z),
            1 => new(value.X, coordinate, value.Z),
            _ => new(value.X, value.Y, coordinate),
        };

    private static bool SmallBox(BoundsInt bounds) =>
        bounds.Size.X <= 64
        && bounds.Size.Y <= 64
        && bounds.Size.Z <= 64
        && (long)bounds.Size.X * bounds.Size.Y * bounds.Size.Z <= 64;
}
