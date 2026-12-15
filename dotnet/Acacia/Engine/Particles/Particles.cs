namespace Acacia.Engine.Particles;

/// <summary>
/// Where a particle system simulates its particles; the component type decides
/// it (<c>ParticleSystem3D.Backend</c>, <c>ParticleSystem2D.Backend</c>).
/// </summary>
public enum ParticleBackend : byte
{
    /// <summary>
    /// The CPU simulates the particles (<c>CpuParticleSystem3D</c>,
    /// <c>CpuParticleSystem2D</c>). Only CPU particles can be read and written
    /// (<c>GetParticles</c>/<c>SetParticles</c>) and collide with physics
    /// colliders.
    /// </summary>
    Cpu = 0,
    /// <summary>
    /// Compute shaders simulate the particles (<c>GpuParticleSystem3D</c>,
    /// <c>GpuParticleSystem2D</c>). Only GPU particles collide with the scene
    /// depth buffer (3D only).
    /// </summary>
    Gpu = 1,
}

/// <summary>The playback state of a particle system.</summary>
public enum ParticleSystemState : byte
{
    /// <summary>Emitting and simulating.</summary>
    Playing = 0,
    /// <summary>Frozen; the live particles stay where they are.</summary>
    Paused = 1,
    /// <summary>Idle, with no live particles.</summary>
    Stopped = 2,
    /// <summary>
    /// No longer emitting, while the live particles finish their lifetimes.
    /// The system becomes <see cref="Stopped"/> once the last one dies.
    /// </summary>
    Finishing = 3,
}

/// <summary>What happens to the live particles when a particle system stops.</summary>
public enum ParticleStopBehavior : byte
{
    /// <summary>Stop emitting and let the live particles finish their lifetimes.</summary>
    StopEmitting = 0,
    /// <summary>Stop emitting and remove every live particle at once.</summary>
    StopEmittingAndClear = 1,
}

/// <summary>Where a particle system's random sequence comes from.</summary>
public enum ParticleSeedMode : byte
{
    /// <summary>
    /// Use the authored <c>Seed</c> as is: every play replays the same
    /// particles.
    /// </summary>
    Fixed = 0,
    /// <summary>
    /// Draw a fresh seed, derived from the authored one, each time playback
    /// starts from <see cref="ParticleSystemState.Stopped"/> and on a restart
    /// that does not keep its seed, so repeated plays and copies differ.
    /// </summary>
    Random = 1,
}

/// <summary>
/// What happens to a particle system's node once the system finishes: its
/// emission ended (or it was stopped with
/// <see cref="ParticleStopBehavior.StopEmitting"/>) and its last particle died.
/// </summary>
public enum ParticleFinishedAction : byte
{
    /// <summary>Nothing; the system stays on its node, stopped.</summary>
    None = 0,
    /// <summary>Deactivate the system's node and its subtree.</summary>
    Disable = 1,
    /// <summary>Destroy the system's node and its subtree.</summary>
    Destroy = 2,
}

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
public sealed class ParticleEffectAsset : Asset
{
}
