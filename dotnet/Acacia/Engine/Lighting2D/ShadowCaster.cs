#nullable enable
using System.Numerics;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A closed polygon (in local entity space) that occludes rays from point
/// lights, producing hard shadows.
///
/// Vertices wind consistently and describe a closed polygon; the renderer
/// transforms them to world space via <c>WorldTransform2D</c> each frame.
/// Concave polygons are supported. An empty polygon disables shadow casting
/// without removing the component.
///
/// Corresponds to the Rust <c>ShadowCaster</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class ShadowCaster : Component2D
{
    internal ShadowCaster(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>
    /// Number of vertices in the shadow-caster polygon. Returns 0 if the
    /// polygon is empty or the entity has no <c>ShadowCaster</c> component.
    /// </summary>
    public int VertexCount
    {
        get
        {
            nuint count = NativeMethods.acacia_shadow_caster_get(Entity.Inner, IntPtr.Zero, 0);
            ThrowIfNativeError(count, "Native ShadowCaster vertex count read failed");
            return (int)count;
        }
    }

    /// <summary>
    /// Copy the polygon vertices into <paramref name="destination"/>. The
    /// caller is responsible for allocating a span at least
    /// <see cref="VertexCount"/> elements long. Returns the number of vertices
    /// written; fewer are written if <paramref name="destination"/> is shorter
    /// than <see cref="VertexCount"/>.
    /// </summary>
    public int GetVertices(Span<Vector2> destination)
    {
        if (destination.IsEmpty)
        {
            nuint count = NativeMethods.acacia_shadow_caster_get(Entity.Inner, IntPtr.Zero, 0);
            ThrowIfNativeError(count, "Native ShadowCaster vertex read failed");
            return 0;
        }

        unsafe
        {
            fixed (Vector2* ptr = destination)
            {
                nuint written = NativeMethods.acacia_shadow_caster_get(
                    Entity.Inner,
                    (nint)ptr,
                    (nuint)destination.Length
                );
                ThrowIfNativeError(written, "Native ShadowCaster vertex read failed");
                return (int)written;
            }
        }
    }

    /// <summary>
    /// Replace the polygon with the vertices in <paramref name="vertices"/>.
    /// An empty span is equivalent to <see cref="Clear"/>.
    /// </summary>
    public void SetVertices(ReadOnlySpan<Vector2> vertices)
    {
        unsafe
        {
            fixed (Vector2* ptr = vertices)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_shadow_caster_set(
                        Entity.Inner,
                        vertices.IsEmpty ? IntPtr.Zero : (nint)ptr,
                        (nuint)vertices.Length
                    )
                );
            }
        }
    }

    /// <summary>Empty the polygon. Shadow casting is disabled until new vertices are set.</summary>
    public void Clear()
    {
        ThrowIfFailed(NativeMethods.acacia_shadow_caster_clear(Entity.Inner));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native ShadowCaster call failed", status));
    }

    private static void ThrowIfNativeError(nuint value, string message)
    {
        if (value == nuint.MaxValue)
            throw new InvalidOperationException(NativeErrors.Describe(message));
    }
}
