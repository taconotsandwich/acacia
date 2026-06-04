namespace Acacia.Engine;

/// <summary>
/// A 2D particle emitter marker for the <c>acacia-vfx</c> <c>ParticleEmitter2D</c> component.
/// </summary>
/// <remarks>
/// The 2D emitter is queryable as a native component, but does not yet expose a
/// dedicated FFI data surface (<c>acacia_particle_emitter_2d_*</c>). The full 2D API mirrors
/// <see cref="ParticleSystem3D"/> with <c>Vector2</c> positions/velocities plus
/// <c>SortLayer</c>/<c>SortOrder</c>.
/// </remarks>
public sealed partial class ParticleSystem2D : Component2D
{
    internal ParticleSystem2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }
}
