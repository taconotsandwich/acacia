namespace Acacia.Engine;

/// <summary>
/// Controls how a particle system's particles are rendered (separate from
/// simulation).
/// </summary>
/// <remarks>
/// TODO(particles): this is a placeholder. In this engine the render settings
/// (<see cref="ParticleRenderMode"/>, <see cref="ParticleSortMode"/>, material,
/// mesh, soft distance) are authored on the <see cref="ParticleEffect"/> asset rather than
/// a separate component, so there is no backing native component or FFI surface
/// yet. The spec section 13 <c>ParticleSystemRenderer</c> shape is preserved
/// here for forward compatibility but is intentionally not wired in this commit.
/// </remarks>
[System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
public sealed partial class ParticleSystemRenderer3D : Component3D
{
    internal ParticleSystemRenderer3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }
}
