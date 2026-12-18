#nullable enable
using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Simple convex or concave polygon collider component for 2D physics, accepting vertices in either winding.
/// </summary>
public sealed partial class PolygonCollider : Collider2D
{
    internal PolygonCollider(EntityRef entity)
        : base(entity) { }

    /// <summary>Number of vertices currently stored on the polygon collider.</summary>
    public int VertexCount
    {
        get
        {
            unsafe
            {
                int count = 0;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_polygon_collider_get_vertex_count(Entity.Inner, (nint)(&count)),
                    "Failed to read PolygonCollider.VertexCount"
                );
                if (count < 0)
                    throw new InvalidOperationException(
                        $"{nameof(VertexCount)} returned invalid negative count {count}."
                    );
                return count;
            }
        }
    }

    /// <summary>Read the polygon's current vertex list.</summary>
    public Vector2[] GetVertices()
    {
        int count = VertexCount;
        if (count <= 0)
            return Array.Empty<Vector2>();
        var floats = new float[count * 2];
        int written;
        unsafe
        {
            fixed (float* buf = floats)
            {
                written = NativeMethods.acacia_polygon_collider_get_vertices(Entity.Inner, (nint)buf, count);
            }
        }
        if (written < 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to read PolygonCollider vertices", StatusCode.InvalidArgument)
            );
        if (written == 0)
            return Array.Empty<Vector2>();
        if (written > count)
            throw new InvalidOperationException(
                $"PolygonCollider returned {written} vertices for reported count {count}."
            );
        var result = new Vector2[written];
        for (int i = 0; i < written; i++)
        {
            result[i] = new Vector2(floats[i * 2], floats[i * 2 + 1]);
            PhysicsGuards.RequireFinite(result[i], $"{nameof(GetVertices)}[{i}]");
        }
        return result;
    }

    /// <summary>Replace the polygon's vertex list with a simple convex or concave outline in either winding.</summary>
    public unsafe void SetVertices(Vector2[] vertices)
    {
        if (vertices == null)
            throw new ArgumentNullException(nameof(vertices));
        if (vertices.Length == 0)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_polygon_collider_set(Entity.Inner, IntPtr.Zero, 0),
                "Failed to clear PolygonCollider vertices"
            );
            return;
        }
        var floats = new float[vertices.Length * 2];
        for (int i = 0; i < vertices.Length; i++)
        {
            RuntimeReferenceGuards.RequireFinite(vertices[i], $"{nameof(vertices)}[{i}]");
            floats[i * 2] = vertices[i].X;
            floats[i * 2 + 1] = vertices[i].Y;
        }
        fixed (float* buf = floats)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_polygon_collider_set(Entity.Inner, (nint)buf, vertices.Length),
                "Failed to write PolygonCollider vertices"
            );
        }
    }
}
