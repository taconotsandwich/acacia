using Acacia.Engine.Particles;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// Renderer-facing wrapper for a 3D particle system.
/// </summary>
/// <remarks>
/// The native VFX stack stores renderer authoring such as
/// <see cref="ParticleRenderMode"/>, <see cref="ParticleSortMode"/>, texture, and
/// soft-particle distance on the referenced <see cref="ParticleEffect"/> asset.
/// This component is therefore a renderer facade over the same native
/// <c>ParticleSystem3D</c> component exposed by <see cref="ParticleSystem3D"/>.
/// </remarks>
public sealed partial class ParticleSystemRenderer3D : Renderer3D
{
    internal ParticleSystemRenderer3D(EntityRef entity) : base(entity) { }

    /// <summary>Return the entity's particle renderer wrapper, throwing if absent.</summary>
    public static ParticleSystemRenderer3D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<ParticleSystemRenderer3D>(entity.Inner, out var renderer)
            ? renderer!
            : throw new InvalidOperationException("Entity does not have a ParticleSystemRenderer3D component.");

    /// <summary>The particle system that backs this renderer facade.</summary>
    public ParticleSystem3D ParticleSystem =>
        ComponentRegistry.TryGet<ParticleSystem3D>(Entity.Inner, out var particleSystem)
            ? particleSystem!
            : throw new InvalidOperationException("Entity does not have a ParticleSystem3D component.");

    /// <summary>The effect asset that supplies this renderer's authored render settings.</summary>
    public AssetRef<ParticleEffect> Effect
    {
        get => ParticleSystem.Effect;
        set => ParticleSystem.Effect = value;
    }

    /// <summary>Whether the backing particle system is currently emitting.</summary>
    public override bool Enabled
    {
        get => ParticleSystem.Enabled;
        set => ParticleSystem.Enabled = value;
    }
}
