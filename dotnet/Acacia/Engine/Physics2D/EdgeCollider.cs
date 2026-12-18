#nullable enable
using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Edge collider component for 2D physics: an open polyline with one segment
/// between each consecutive pair of points. Repeat the first point at the end
/// to close the outline.
/// </summary>
public sealed partial class EdgeCollider : Collider2D
{
    /// <summary>Fewest points an edge polyline needs: one segment.</summary>
    private const int MinPointCount = 2;

    internal EdgeCollider(EntityRef entity)
        : base(entity) { }

    /// <summary>Number of points currently stored on the edge polyline.</summary>
    public int PointCount
    {
        get
        {
            unsafe
            {
                int count = 0;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_edge_collider_get_point_count(Entity.Inner, (nint)(&count)),
                    "Failed to read EdgeCollider.PointCount"
                );
                if (count < 0)
                    throw new InvalidOperationException(
                        $"{nameof(PointCount)} returned invalid negative count {count}."
                    );
                return count;
            }
        }
    }

    /// <summary>Read the polyline's current points, in local space.</summary>
    public Vector2[] GetPoints()
    {
        int count = PointCount;
        if (count <= 0)
            return Array.Empty<Vector2>();
        var floats = new float[count * 2];
        int written;
        unsafe
        {
            fixed (float* buf = floats)
            {
                written = NativeMethods.acacia_edge_collider_get_points(Entity.Inner, (nint)buf, count);
            }
        }
        if (written < 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to read EdgeCollider points", StatusCode.InvalidArgument)
            );
        if (written == 0)
            return Array.Empty<Vector2>();
        if (written > count)
            throw new InvalidOperationException($"EdgeCollider returned {written} points for reported count {count}.");
        var result = new Vector2[written];
        for (int i = 0; i < written; i++)
        {
            result[i] = new Vector2(floats[i * 2], floats[i * 2 + 1]);
            PhysicsGuards.RequireFinite(result[i], $"{nameof(GetPoints)}[{i}]");
        }
        return result;
    }

    /// <summary>Replace the polyline's points, in local space. Needs at least two finite points.</summary>
    public unsafe void SetPoints(ReadOnlySpan<Vector2> points)
    {
        if (points.Length < MinPointCount)
            throw new ArgumentException(
                $"An edge collider needs at least {MinPointCount} points, got {points.Length}.",
                nameof(points)
            );
        var floats = new float[points.Length * 2];
        for (int i = 0; i < points.Length; i++)
        {
            RuntimeReferenceGuards.RequireFinite(points[i], $"{nameof(points)}[{i}]");
            floats[i * 2] = points[i].X;
            floats[i * 2 + 1] = points[i].Y;
        }
        fixed (float* buf = floats)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_edge_collider_set_points(Entity.Inner, (nint)buf, points.Length),
                "Failed to write EdgeCollider points"
            );
        }
    }
}
