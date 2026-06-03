namespace Acacia.Engine;

/// <summary>
/// A 2D particle emitter (the <c>acacia-vfx</c> <c>ParticleEmitter2D</c> component).
/// </summary>
/// <remarks>
/// TODO(particles): this is a placeholder. The 2D emitter needs its own FFI
/// surface (<c>acacia_particle_emitter_2d_*</c>) and a managed-component kind
/// entry before it can be queried via <c>Entity.Get&lt;ParticleSystem2D&gt;()</c>
/// or carry data. The full 2D API (spec section 13) mirrors
/// <see cref="ParticleSystem3D"/> with <c>Vector2</c> positions/velocities plus
/// <c>SortLayer</c>/<c>SortOrder</c>. It is intentionally not wired in this
/// commit, which exposes only the 3D <see cref="ParticleSystem3D"/>.
/// </remarks>
public sealed partial class ParticleSystem2D : Component2D
{
    internal ParticleSystem2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }
}
