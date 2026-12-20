using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Terrain2D;

public sealed partial class Terrain2D : Component2D
{
    internal Terrain2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    public static Terrain2D Of(Entity entity) =>
        ComponentRegistry.TryGet<Terrain2D>(entity, out var terrain)
            ? terrain!
            : throw new InvalidOperationException("Entity does not have a Terrain2D component.");

    public unsafe ShapeProfileAsset? Profile
    {
        get
        {
            byte* bytes = stackalloc byte[16];
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_get_profile(Entity, (nint)bytes));
            Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(bytes, 16));
            return id == Guid.Empty ? null : new ShapeProfileAsset { Id = AssetId.FromUuid(id) };
        }
        set
        {
            if (value is not null)
                RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            byte* bytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(value?.Id.Value ?? Guid.Empty, new Span<byte>(bytes, 16));
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_profile(Entity, (nint)bytes));
        }
    }

    public bool IsOpenEnded
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_is_open_ended) != 0;
        set =>
            ShapeOutline.Check(
                NativeMethods.acacia_terrain2d_set_is_open_ended(Entity, ShapeOutline.Flag(value))
            );
    }

    public int SplineDetail
    {
        get => Read<int>(NativeMethods.acacia_terrain2d_get_spline_detail);
        set
        {
            RequireDetail(value);
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_spline_detail(Entity, value));
        }
    }

    public float CornerAngleThreshold
    {
        get => Read<float>(NativeMethods.acacia_terrain2d_get_corner_angle_threshold);
        set
        {
            if (!float.IsFinite(value) || value < 0f || value > 180f)
                throw new ArgumentOutOfRangeException(nameof(value));
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_corner_angle_threshold(Entity, value));
        }
    }

    public float FillPixelsPerUnit
    {
        get => Read<float>(NativeMethods.acacia_terrain2d_get_fill_pixels_per_unit);
        set
        {
            if (!float.IsFinite(value) || value <= 0f)
                throw new ArgumentOutOfRangeException(nameof(value));
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_fill_pixels_per_unit(Entity, value));
        }
    }

    public bool WorldSpaceUV
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_world_space_uv) != 0;
        set =>
            ShapeOutline.Check(
                NativeMethods.acacia_terrain2d_set_world_space_uv(Entity, ShapeOutline.Flag(value))
            );
    }

    public bool StretchUV
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_stretch_uv) != 0;
        set =>
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_stretch_uv(Entity, ShapeOutline.Flag(value)));
    }

    public unsafe Color Color
    {
        get => Read<Color>(NativeMethods.acacia_terrain2d_get_color);
        set
        {
            if (
                !float.IsFinite(value.R)
                || !float.IsFinite(value.G)
                || !float.IsFinite(value.B)
                || !float.IsFinite(value.A)
            )
                throw new ArgumentOutOfRangeException(nameof(value));
            Color color = value;
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_color(Entity, (nint)(&color)));
        }
    }

    public byte SortLayer
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_sort_layer);
        set => ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_sort_layer(Entity, value));
    }

    public short SortOrder
    {
        get => checked((short)Read<int>(NativeMethods.acacia_terrain2d_get_sort_order));
        set => ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_sort_order(Entity, value));
    }

    public bool UpdateCollider
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_update_collider) != 0;
        set =>
            ShapeOutline.Check(
                NativeMethods.acacia_terrain2d_set_update_collider(Entity, ShapeOutline.Flag(value))
            );
    }

    public int ColliderDetail
    {
        get => Read<int>(NativeMethods.acacia_terrain2d_get_collider_detail);
        set
        {
            RequireDetail(value);
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_collider_detail(Entity, value));
        }
    }

    public float ColliderOffset
    {
        get => Read<float>(NativeMethods.acacia_terrain2d_get_collider_offset);
        set
        {
            if (!float.IsFinite(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_collider_offset(Entity, value));
        }
    }

    public int PointCount => ShapeOutline.RequireCount(NativeMethods.acacia_terrain2d_get_point_count(Entity));

    public unsafe ShapePoint GetPoint(int index)
    {
        RequireIndex(index, false);
        FfiShapePoint point = default;
        ShapeOutline.Check(NativeMethods.acacia_terrain2d_get_point(Entity, index, (nint)(&point)));
        return ShapePoint.FromNative(point);
    }

    public unsafe void SetPoint(int index, ShapePoint point)
    {
        RequireIndex(index, false);
        var native = point.ToNative();
        ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_point(Entity, index, (nint)(&native)));
    }

    public unsafe void InsertPoint(int index, ShapePoint point)
    {
        RequireIndex(index, true);
        var native = point.ToNative();
        ShapeOutline.Check(NativeMethods.acacia_terrain2d_insert_point(Entity, index, (nint)(&native)));
    }

    public void RemovePoint(int index)
    {
        RequireIndex(index, false);
        ShapeOutline.Check(NativeMethods.acacia_terrain2d_remove_point(Entity, index));
    }

    public unsafe ShapePoint[] GetPoints()
    {
        int count = PointCount;
        var native = new FfiShapePoint[count];
        fixed (FfiShapePoint* pointer = native)
        {
            int written = ShapeOutline.RequireCount(
                NativeMethods.acacia_terrain2d_get_points(Entity, (nint)pointer, count)
            );
            if (written != count)
                throw new InvalidOperationException("Terrain2D points changed during the read.");
        }
        var points = new ShapePoint[count];
        for (int index = 0; index < count; index++)
            points[index] = ShapePoint.FromNative(native[index]);
        return points;
    }

    public unsafe void SetPoints(ReadOnlySpan<ShapePoint> points)
    {
        var native = ShapePoint.ToNative(points);
        fixed (FfiShapePoint* pointer = native)
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_set_points(Entity, (nint)pointer, native.Length));
    }

    public unsafe void GetOutline(List<Vector2> results)
    {
        ArgumentNullException.ThrowIfNull(results);
        int count = ShapeOutline.RequireCount(NativeMethods.acacia_terrain2d_get_outline(Entity, 0, 0));
        var outline = new Vector2[count];
        fixed (Vector2* pointer = outline)
        {
            int written = ShapeOutline.RequireCount(
                NativeMethods.acacia_terrain2d_get_outline(Entity, (nint)pointer, count)
            );
            results.Clear();
            for (int index = 0; index < written; index++)
                results.Add(outline[index]);
        }
    }

    public unsafe Rect LocalBounds
    {
        get
        {
            float* bounds = stackalloc float[4];
            ShapeOutline.Check(NativeMethods.acacia_terrain2d_get_local_bounds(Entity, (nint)bounds));
            return new Rect(bounds[0], bounds[1], bounds[2], bounds[3]);
        }
    }

    private delegate StatusCode Getter(global::Acacia.Engine.Entity entity, IntPtr output);

    private unsafe T Read<T>(Getter getter)
        where T : unmanaged
    {
        T value = default;
        ShapeOutline.Check(getter(Entity, (nint)(&value)));
        return value;
    }

    private static void RequireDetail(int value)
    {
        if (value < 1 || value > 64)
            throw new ArgumentOutOfRangeException(nameof(value));
    }

    private void RequireIndex(int index, bool append)
    {
        if (index < 0 || (append ? index > PointCount : index >= PointCount))
            throw new ArgumentOutOfRangeException(nameof(index));
    }
}
