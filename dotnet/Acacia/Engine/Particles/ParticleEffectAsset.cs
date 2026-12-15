namespace Acacia.Engine.Particles;

/// <summary>
/// The particle effect asset (<c>.acaciavfx</c>) a particle system plays.
/// </summary>
/// <remarks>
/// Everything about what a system emits and how its particles behave and draw
/// (emission, shape, start values, modifiers, rendering, collision, events,
/// sub-emitters and the parameters scripts can override) lives on this asset
/// and is evaluated by the native runtime. This managed type is the typed
/// <see cref="AssetRef{T}"/> target for effect references.
/// </remarks>
[AssetCatalogType("acacia.vfx.particleeffect")]
public sealed class ParticleEffectAsset : Asset { }
