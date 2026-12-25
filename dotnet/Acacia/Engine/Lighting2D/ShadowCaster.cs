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
    internal ShadowCaster(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>
    /// The polygon vertices in local space. Reading returns a copy; assigning
    /// an empty list is equivalent to <see cref="Clear"/>.
    /// </summary>
    public IReadOnlyList<Vector2> Shape
    {
        get
        {
            nuint total = 0;
            unsafe
            {
                ThrowIfFailed(NativeMethods.acacia_shadow_caster_get_shape(Entity, IntPtr.Zero, 0, (nint)(&total)));
                if (total == 0)
                    return Array.Empty<Vector2>();
                var copy = new Vector2[checked((int)total)];
                fixed (Vector2* ptr = copy)
                {
                    ThrowIfFailed(
                        NativeMethods.acacia_shadow_caster_get_shape(Entity, (nint)ptr, total, (nint)(&total))
                    );
                }
                return copy;
            }
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            Vector2[] copy = value is Vector2[] array ? array : [.. value];
            unsafe
            {
                fixed (Vector2* ptr = copy)
                {
                    Light2DException.ThrowIfFailed(
                        NativeMethods.acacia_shadow_caster_set_shape(
                            Entity,
                            copy.Length == 0 ? IntPtr.Zero : (nint)ptr,
                            (nuint)copy.Length
                        ),
                        "Native ShadowCaster call failed"
                    );
                }
            }
        }
    }

    /// <summary>Empty the polygon. Shadow casting is disabled until new vertices are set.</summary>
    public void Clear() => ThrowIfFailed(NativeMethods.acacia_shadow_caster_clear(Entity));

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native ShadowCaster call failed", status));
    }
}
