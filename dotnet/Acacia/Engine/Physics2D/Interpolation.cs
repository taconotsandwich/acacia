#nullable enable

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Per-rigidbody render-rate interpolation mode for 2D physics. <see cref="Interpolate"/>
/// causes the renderer to lerp between the previous and current physics-step
/// global transform of this body.
/// </summary>
public enum Interpolation : byte
{
    None = 0,
    Interpolate = 1,
}
