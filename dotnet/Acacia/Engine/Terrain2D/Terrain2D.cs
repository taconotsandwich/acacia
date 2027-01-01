using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Terrain2D;

/// <summary>
/// A 2D terrain shape: a fill and edge sprites along a <see cref="Spline"/>, open or
/// closed, with a <see cref="ShapePointStyle"/> for each of its points.
/// </summary>
public sealed partial class Terrain2D : Component2D
{
    /// <summary>Stands in for the native terrain where a host cannot reach the runtime's exports.</summary>
    internal static readonly AsyncLocal<ITerrain2DQuery?> Query = new();

    internal Terrain2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    public static Terrain2D Of(Entity entity) =>
        ComponentRegistry.TryGet<Terrain2D>(entity, out var terrain)
            ? terrain!
            : throw new InvalidOperationException("Entity does not have a Terrain2D component.");

    /// <summary>The fill and edge sprites the terrain draws with, or null for none.</summary>
    public unsafe AssetRef<ShapeProfileAsset>? Profile
    {
        get
        {
            byte* bytes = stackalloc byte[16];
            Check(NativeMethods.acacia_terrain2d_get_profile(Entity, (nint)bytes));
            Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(bytes, 16));
            return id == Guid.Empty ? null : AssetRef<ShapeProfileAsset>.From(id);
        }
        set
        {
            if (value is not null)
                RuntimeReferenceGuards.RequireAssetId(value.Value.Id, nameof(value));
            byte* bytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(value?.Id.Value ?? Guid.Empty, new Span<byte>(bytes, 16));
            Check(NativeMethods.acacia_terrain2d_set_profile(Entity, (nint)bytes));
        }
    }

    public int SplineDetail
    {
        get => Read<int>(NativeMethods.acacia_terrain2d_get_spline_detail);
        set
        {
            RequireDetail(value);
            Check(NativeMethods.acacia_terrain2d_set_spline_detail(Entity, value));
        }
    }

    /// <summary>
    /// The turn, in radians from 0 through pi, above which a corner sprite replaces the
    /// joint at a point.
    /// </summary>
    public float CornerAngleThreshold
    {
        get => Read<float>(NativeMethods.acacia_terrain2d_get_corner_angle_threshold);
        set
        {
            if (!float.IsFinite(value) || value < 0f || value > MathF.PI)
                throw new ArgumentOutOfRangeException(nameof(value));
            Check(NativeMethods.acacia_terrain2d_set_corner_angle_threshold(Entity, value));
        }
    }

    public float FillPixelsPerUnit
    {
        get => Read<float>(NativeMethods.acacia_terrain2d_get_fill_pixels_per_unit);
        set
        {
            if (!float.IsFinite(value) || value <= 0f)
                throw new ArgumentOutOfRangeException(nameof(value));
            Check(NativeMethods.acacia_terrain2d_set_fill_pixels_per_unit(Entity, value));
        }
    }

    public bool WorldSpaceUV
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_world_space_uv) != 0;
        set => Check(NativeMethods.acacia_terrain2d_set_world_space_uv(Entity, Flag(value)));
    }

    public bool StretchUV
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_stretch_uv) != 0;
        set => Check(NativeMethods.acacia_terrain2d_set_stretch_uv(Entity, Flag(value)));
    }

    public unsafe Color Color
    {
        get => Read<Color>(NativeMethods.acacia_terrain2d_get_color);
        set
        {
            Color color = value;
            Check(NativeMethods.acacia_terrain2d_set_color(Entity, (nint)(&color)));
        }
    }

    public SortLayer SortLayer
    {
        get => new(Read<byte>(NativeMethods.acacia_terrain2d_get_sort_layer));
        set => Check(NativeMethods.acacia_terrain2d_set_sort_layer(Entity, value.Index));
    }

    public SortOrder SortOrder
    {
        get => new(Read<short>(NativeMethods.acacia_terrain2d_get_sort_order));
        set => Check(NativeMethods.acacia_terrain2d_set_sort_order(Entity, value.Value));
    }

    public bool UpdateCollider
    {
        get => Read<byte>(NativeMethods.acacia_terrain2d_get_update_collider) != 0;
        set => Check(NativeMethods.acacia_terrain2d_set_update_collider(Entity, Flag(value)));
    }

    public int ColliderDetail
    {
        get => Read<int>(NativeMethods.acacia_terrain2d_get_collider_detail);
        set
        {
            RequireDetail(value);
            Check(NativeMethods.acacia_terrain2d_set_collider_detail(Entity, value));
        }
    }

    public float ColliderOffset
    {
        get => Read<float>(NativeMethods.acacia_terrain2d_get_collider_offset);
        set
        {
            if (!float.IsFinite(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            Check(NativeMethods.acacia_terrain2d_set_collider_offset(Entity, value));
        }
    }

    /// <summary>A copy of the spline the terrain follows.</summary>
    public Spline2D Spline
    {
        get
        {
            var (points, _, closed) = ReadSpline(true, false);
            return new Spline2D { Points = points, Closed = closed };
        }
    }

    /// <summary>A copy of the style of each point of <see cref="Spline"/>, in point order.</summary>
    public SplineData<ShapePointStyle> PointStyles => new(ReadSpline(false, true).Styles);

    /// <summary>
    /// Replaces the spline and the style of each of its points in one write; throws when
    /// the styles do not number the points or a style is invalid.
    /// </summary>
    public unsafe void SetSpline(Spline2D spline, SplineData<ShapePointStyle> pointStyles)
    {
        ArgumentNullException.ThrowIfNull(spline);
        ArgumentNullException.ThrowIfNull(pointStyles);
        if (pointStyles.Count != spline.Points.Count)
            throw new ArgumentException("Terrain2D needs one point style per spline point.", nameof(pointStyles));
        var points = ToNative(spline.Points);
        var styles = ToNative(pointStyles.Values);
        fixed (FfiSplinePoint2D* pointBuffer = points)
        fixed (FfiShapePointStyle* styleBuffer = styles)
            Check(
                NativeMethods.acacia_terrain2d_set_spline(
                    Entity,
                    (nint)pointBuffer,
                    (nint)styleBuffer,
                    (uint)points.Length,
                    Flag(spline.Closed)
                )
            );
    }

    public int PointCount => RequireCount(NativeMethods.acacia_terrain2d_get_point_count(Entity));

    /// <summary>Point <paramref name="index"/> of <see cref="Spline"/>.</summary>
    public unsafe SplinePoint2D GetPoint(int index)
    {
        RequireIndex(index, false);
        FfiSplinePoint2D point = default;
        FfiShapePointStyle style = default;
        Check(NativeMethods.acacia_terrain2d_get_point(Entity, index, (nint)(&point), (nint)(&style)));
        return SplinePoint2D.FromNative(point);
    }

    /// <summary>
    /// Replaces point <paramref name="index"/> and its style. Changing one tangent of a
    /// <see cref="SplineTangentMode.Continuous"/> point turns the other to face it.
    /// </summary>
    public unsafe void SetPoint(int index, SplinePoint2D point, ShapePointStyle style)
    {
        RequireIndex(index, false);
        var nativePoint = ToNative(point);
        var nativeStyle = style.ToNative();
        Check(NativeMethods.acacia_terrain2d_set_point(Entity, index, (nint)(&nativePoint), (nint)(&nativeStyle)));
    }

    public unsafe void InsertPoint(int index, SplinePoint2D point, ShapePointStyle style)
    {
        RequireIndex(index, true);
        var nativePoint = ToNative(point);
        var nativeStyle = style.ToNative();
        Check(NativeMethods.acacia_terrain2d_insert_point(Entity, index, (nint)(&nativePoint), (nint)(&nativeStyle)));
    }

    public void RemovePoint(int index)
    {
        RequireIndex(index, false);
        Check(NativeMethods.acacia_terrain2d_remove_point(Entity, index));
    }

    /// <summary>
    /// Fills <paramref name="results"/> (cleared first) with the outline the terrain draws,
    /// flattened at its <see cref="SplineDetail"/>, and returns the number of its points.
    /// </summary>
    public unsafe int GetOutline(List<Vector2> results)
    {
        ArgumentNullException.ThrowIfNull(results);
        int count = RequireCount(NativeMethods.acacia_terrain2d_get_outline(Entity, 0, 0));
        var outline = new Vector2[count];
        fixed (Vector2* pointer = outline)
        {
            int written = RequireCount(NativeMethods.acacia_terrain2d_get_outline(Entity, (nint)pointer, count));
            results.Clear();
            for (int index = 0; index < written; index++)
                results.Add(outline[index]);
            return written;
        }
    }

    public unsafe Rect LocalBounds
    {
        get
        {
            float* bounds = stackalloc float[4];
            Check(NativeMethods.acacia_terrain2d_get_local_bounds(Entity, (nint)bounds));
            return new Rect(bounds[0], bounds[1], bounds[2], bounds[3]);
        }
    }

    /// <summary>
    /// Fills <paramref name="results"/> (cleared first) with the outline a terrain on
    /// <paramref name="spline"/> draws: a straight side flattens to its end point and a
    /// curved segment to <paramref name="detail"/> samples, taken within 1 through 64. A
    /// closed outline runs counterclockwise from the first point without repeating it; a
    /// closed spline needs three points and an open one two, or the outline is empty.
    /// Returns the number of its points.
    /// </summary>
    public static unsafe int ComputeOutline(Spline2D spline, int detail, List<Vector2> results)
    {
        ArgumentNullException.ThrowIfNull(spline);
        ArgumentNullException.ThrowIfNull(results);
        if (Query.Value is { } query)
        {
            var computed = query.ComputeOutline(spline.Points, spline.Closed, detail);
            results.Clear();
            results.AddRange(computed);
            return computed.Length;
        }
        var points = ToNative(spline.Points);
        fixed (FfiSplinePoint2D* pointer = points)
        {
            int count = RequireCount(
                NativeMethods.acacia_terrain2d_compute_outline(
                    (nint)pointer,
                    (uint)points.Length,
                    Flag(spline.Closed),
                    detail,
                    0,
                    0
                )
            );
            var outline = new Vector2[count];
            fixed (Vector2* output = outline)
            {
                int written = RequireCount(
                    NativeMethods.acacia_terrain2d_compute_outline(
                        (nint)pointer,
                        (uint)points.Length,
                        Flag(spline.Closed),
                        detail,
                        (nint)output,
                        count
                    )
                );
                results.Clear();
                for (int index = 0; index < written; index++)
                    results.Add(outline[index]);
                return written;
            }
        }
    }

    /// <summary>
    /// Where <see cref="Spline2D.TrySplit"/> at <paramref name="fraction"/> inserts its
    /// point, and the style a terrain gives it: the height blends between the segment's
    /// ends, the sprite variant is the segment start's and the corner flag is set. False
    /// when the spline has no segment.
    /// </summary>
    public static unsafe bool TrySplitStyle(
        Spline2D spline,
        SplineData<ShapePointStyle> pointStyles,
        float fraction,
        out int index,
        out ShapePointStyle style
    )
    {
        ArgumentNullException.ThrowIfNull(spline);
        ArgumentNullException.ThrowIfNull(pointStyles);
        RuntimeReferenceGuards.RequireFinite(fraction, nameof(fraction));
        if (pointStyles.Count != spline.Points.Count)
            throw new ArgumentException("Terrain2D needs one point style per spline point.", nameof(pointStyles));
        var styles = ToNative(pointStyles.Values);
        if (Query.Value is { } query)
            return query.TrySplitStyle(
                spline.Points,
                pointStyles.Values,
                spline.Closed,
                fraction,
                out index,
                out style
            );
        var points = ToNative(spline.Points);
        byte found = 0;
        int nativeIndex = 0;
        FfiShapePointStyle nativeStyle = default;
        fixed (FfiSplinePoint2D* pointBuffer = points)
        fixed (FfiShapePointStyle* styleBuffer = styles)
            Check(
                NativeMethods.acacia_terrain2d_split_style(
                    (nint)pointBuffer,
                    (nint)styleBuffer,
                    (uint)points.Length,
                    Flag(spline.Closed),
                    fraction,
                    (nint)(&found),
                    (nint)(&nativeIndex),
                    (nint)(&nativeStyle)
                )
            );
        index = nativeIndex;
        style = ShapePointStyle.FromNative(nativeStyle);
        return found != 0;
    }

    private delegate StatusCode Getter(global::Acacia.Engine.Entity entity, IntPtr output);

    private unsafe T Read<T>(Getter getter)
        where T : unmanaged
    {
        T value = default;
        Check(getter(Entity, (nint)(&value)));
        return value;
    }

    private unsafe (SplinePoint2D[] Points, ShapePointStyle[] Styles, bool Closed) ReadSpline(bool points, bool styles)
    {
        uint count = 0;
        byte closed = 0;
        Check(NativeMethods.acacia_terrain2d_get_spline(Entity, 0, 0, 0, (nint)(&count), (nint)(&closed)));
        var nativePoints = new FfiSplinePoint2D[points ? count : 0];
        var nativeStyles = new FfiShapePointStyle[styles ? count : 0];
        uint written = 0;
        fixed (FfiSplinePoint2D* pointBuffer = nativePoints)
        fixed (FfiShapePointStyle* styleBuffer = nativeStyles)
            Check(
                NativeMethods.acacia_terrain2d_get_spline(
                    Entity,
                    (nint)pointBuffer,
                    (nint)styleBuffer,
                    count,
                    (nint)(&written),
                    (nint)(&closed)
                )
            );
        if (written != count)
            throw new InvalidOperationException("Terrain2D points changed during the read.");
        return (
            Array.ConvertAll(nativePoints, SplinePoint2D.FromNative),
            Array.ConvertAll(nativeStyles, ShapePointStyle.FromNative),
            closed != 0
        );
    }

    private static FfiSplinePoint2D ToNative(SplinePoint2D point)
    {
        RuntimeReferenceGuards.RequireFinite(point.Position, nameof(point));
        RuntimeReferenceGuards.RequireFinite(point.InTangent, nameof(point));
        RuntimeReferenceGuards.RequireFinite(point.OutTangent, nameof(point));
        if ((byte)point.Mode > (byte)SplineTangentMode.Broken)
            throw new ArgumentOutOfRangeException(nameof(point));
        return point.ToNative();
    }

    /// <summary>The wire form of a spline's points, which the spline validated when it took them.</summary>
    private static FfiSplinePoint2D[] ToNative(IReadOnlyList<SplinePoint2D> points)
    {
        var native = new FfiSplinePoint2D[points.Count];
        for (int index = 0; index < native.Length; index++)
            native[index] = points[index].ToNative();
        return native;
    }

    private static FfiShapePointStyle[] ToNative(IReadOnlyList<ShapePointStyle> styles)
    {
        var native = new FfiShapePointStyle[styles.Count];
        for (int index = 0; index < native.Length; index++)
            native[index] = styles[index].ToNative();
        return native;
    }

    private static byte Flag(bool value) => value ? (byte)1 : (byte)0;

    private static int RequireCount(int count) =>
        count >= 0 ? count : throw new InvalidOperationException(NativeErrors.Describe("Native Terrain2D call failed"));

    private static void Check(StatusCode status) =>
        Terrain2DException.ThrowIfFailed(status, "Native Terrain2D call failed");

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
