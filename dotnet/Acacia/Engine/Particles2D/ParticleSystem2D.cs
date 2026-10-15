using System.Buffers;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// Plays a <see cref="ParticleEffect"/> on a 2D node (the <c>acacia-vfx</c>
/// <c>ParticleSystem2D</c> component).
/// </summary>
/// <remarks>
/// <para>
/// What the system emits and how its particles behave and draw lives on the
/// effect asset. This component carries the per-instance settings (effect,
/// backend, seed, particle cap, playback speed, draw order), the playback state,
/// the effect's named <see cref="Parameters"/> and, on the CPU backend, the live
/// particles.
/// </para>
/// <para>
/// Particles draw for the cameras that see the node's
/// <see cref="RenderLayers"/>. Death, collision and finished events arrive as
/// <see cref="ParticleDeathEvent2D"/>, <see cref="ParticleCollisionEvent2D"/> and
/// <see cref="ParticleSystemFinishedEvent2D"/>.
/// </para>
/// </remarks>
public sealed partial class ParticleSystem2D : Component2D
{
    private readonly ParticleSystemNative _native;

    internal ParticleSystem2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
        _native = new ParticleSystemNative(entity.Inner, ParticleSystemNative.Dimension2D, nameof(ParticleSystem2D));
    }

    /// <summary>The particle system on <paramref name="entity"/>.</summary>
    /// <exception cref="InvalidOperationException">The entity has no <see cref="ParticleSystem2D"/>.</exception>
    public static ParticleSystem2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<ParticleSystem2D>(entity.Inner, out var system)
            ? system!
            : throw new InvalidOperationException("Entity does not have a ParticleSystem2D component.");

    // -- Authored settings -------------------------------------------------

    /// <summary>The effect the system plays.</summary>
    /// <remarks>
    /// <see cref="AssetRef{T}.Empty"/> when the system names no effect; a
    /// system without an effect spawns nothing. Assign
    /// <see cref="AssetRef{T}.Empty"/> to clear it.
    /// </remarks>
    public AssetRef<ParticleEffect> Effect
    {
        get => _native.Effect;
        set => _native.Effect = value;
    }

    /// <summary>Where the particles simulate.</summary>
    public ParticleBackend Backend
    {
        get => _native.Backend;
        set => _native.Backend = value;
    }

    /// <summary>The random seed; see <see cref="SeedMode"/>.</summary>
    public ulong Seed
    {
        get => _native.Seed;
        set => _native.Seed = value;
    }

    /// <summary>Whether every play replays <see cref="Seed"/> or draws a new seed.</summary>
    public ParticleSeedMode SeedMode
    {
        get => _native.SeedMode;
        set => _native.SeedMode = value;
    }

    /// <summary>
    /// The most particles alive at once. <c>0</c> (the default) takes the cap
    /// from the effect.
    /// </summary>
    public int MaxParticles
    {
        get => _native.MaxParticles;
        set => _native.MaxParticles = value;
    }

    /// <summary>Whether a new system starts playing on its own.</summary>
    public bool AutoPlay
    {
        get => _native.AutoPlay;
        set => _native.AutoPlay = value;
    }

    /// <summary>
    /// How fast the system's time runs relative to the frame's: <c>1</c> is
    /// real time, <c>0</c> freezes it. Finite and not negative.
    /// </summary>
    public float SimulationSpeed
    {
        get => _native.SimulationSpeed;
        set => _native.SimulationSpeed = value;
    }

    /// <summary>
    /// Where the system draws among the others: lower draws first, so a higher
    /// order shows on top. Camera-distance sorting only applies between systems
    /// of the same order.
    /// </summary>
    public int SortingOrder
    {
        get => _native.SortingOrder;
        set => _native.SortingOrder = value;
    }

    /// <summary>What happens to the node once the system finishes.</summary>
    public ParticleFinishedAction FinishedAction
    {
        get => _native.FinishedAction;
        set => _native.FinishedAction = value;
    }

    /// <summary>The render layers of the system's node; cameras outside them do not draw it.</summary>
    public RenderLayerMask RenderLayers
    {
        get => Node.RenderLayers;
        set => Node.RenderLayers = value;
    }

    // -- State ---------------------------------------------------------------

    /// <summary>The playback state.</summary>
    public ParticleSystemState State => _native.State;

    /// <summary>Whether the system is <see cref="ParticleSystemState.Playing"/>.</summary>
    public bool IsPlaying => State == ParticleSystemState.Playing;

    /// <summary>Whether the system is <see cref="ParticleSystemState.Paused"/>.</summary>
    public bool IsPaused => State == ParticleSystemState.Paused;

    /// <summary>Whether the system is <see cref="ParticleSystemState.Stopped"/>.</summary>
    public bool IsStopped => State == ParticleSystemState.Stopped;

    /// <summary>Whether the effect's own emission still releases particles (queued emits aside).</summary>
    public bool IsEmitting => _native.IsEmitting;

    /// <summary>Whether the system has anything left: it is not stopped. A paused system is alive.</summary>
    public bool IsAlive => _native.IsAlive;

    /// <summary>The number of live particles, sub-emitters' excluded.</summary>
    /// <remarks>
    /// On the GPU backend this is the device's count as of its latest readback,
    /// a few frames behind (and <c>0</c> on the web).
    /// </remarks>
    public int ParticleCount => _native.ParticleCount;

    /// <summary>Particles queued by <c>Emit</c> and not yet spawned.</summary>
    public int PendingEmit => _native.PendingEmit;

    /// <summary>Seconds simulated since playback started, the start delay included.</summary>
    public float PlaybackTime => _native.PlaybackTime;

    /// <summary>The effect's named parameters, overridden for this system.</summary>
    public ParticleParameters Parameters => new(_native);

    // -- Playback ------------------------------------------------------------

    /// <summary>
    /// Start from the beginning (when stopped), resume (when paused) or start
    /// emitting again (when finishing; the live particles stay).
    /// </summary>
    public void Play() => _native.Play();

    /// <summary>Freeze the system, keeping its particles.</summary>
    public void Pause() => _native.Pause();

    /// <summary>Stop emitting.</summary>
    /// <param name="behavior">
    /// Whether the live particles finish their lifetimes (the default) or are
    /// removed at once.
    /// </param>
    public void Stop(ParticleStopBehavior behavior = ParticleStopBehavior.StopEmitting) =>
        _native.Stop(behavior);

    /// <summary>Remove every particle and play again from the beginning.</summary>
    /// <param name="keepSeed">
    /// Replay the previous play's particles; otherwise a
    /// <see cref="ParticleSeedMode.Random"/> system draws a new seed.
    /// </param>
    public void Restart(bool keepSeed = false) => _native.Restart(keepSeed);

    /// <summary>
    /// Remove every live particle (sub-emitters' included), queued emit and
    /// queued <see cref="Simulate"/>, without changing the playback state.
    /// </summary>
    public void Clear() => _native.Clear();

    /// <summary>
    /// Advance the system by <paramref name="seconds"/> at once and leave it
    /// paused: start an effect partway through, or scrub it.
    /// </summary>
    /// <param name="seconds">Seconds to advance; finite and not negative.</param>
    /// <param name="restart">
    /// Start over from the beginning with the same seed first; otherwise
    /// continue from where the system is (a stopped system starts playing).
    /// </param>
    /// <remarks>
    /// Runs at the system's next update, in fixed 1/30 s steps. Events are not
    /// reported for the skipped time and sub-emitters do not advance.
    /// </remarks>
    public void Simulate(float seconds, bool restart = true) => _native.Simulate(seconds, restart);

    // -- Emission ------------------------------------------------------------

    /// <summary>
    /// Queue <paramref name="count"/> particles for the next update, spawned
    /// like the effect's own emission (up to the particle cap).
    /// </summary>
    /// <remarks>
    /// A stopped system runs without emitting of its own and finishes once the
    /// particles die.
    /// </remarks>
    public void Emit(int count) => _native.Emit(count);

    /// <summary>
    /// Queue <paramref name="count"/> particles for the next update with
    /// <paramref name="overrides"/> replacing their spawn position, velocity or
    /// start values.
    /// </summary>
    public void Emit(int count, in ParticleEmitParams2D overrides) => _native.Emit(count, overrides.ToFfi());

    // -- Particle access (CPU backend) ---------------------------------------

    /// <summary>Copy live particles, in world space, into <paramref name="destination"/>.</summary>
    /// <returns>
    /// How many were copied: the smaller of <see cref="ParticleCount"/> and the
    /// destination's length.
    /// </returns>
    /// <exception cref="InvalidOperationException">The system runs on the GPU backend.</exception>
    public int GetParticles(Span<Particle2D> destination)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(destination.Length);
        try
        {
            int copied = _native.GetParticles(buffer.AsSpan(0, destination.Length));
            for (int i = 0; i < copied; i++)
                destination[i] = Particle2D.FromFfi(buffer[i]);
            return copied;
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
    }

    /// <summary>Replace the live particles with <paramref name="particles"/> (world space).</summary>
    /// <returns>How many the system kept; never more than its particle capacity allows.</returns>
    /// <remarks>
    /// Particles that stay alive keep their random seeds, so per-particle
    /// random values do not change.
    /// </remarks>
    /// <exception cref="InvalidOperationException">The system runs on the GPU backend.</exception>
    public int SetParticles(ReadOnlySpan<Particle2D> particles)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(particles.Length);
        try
        {
            for (int i = 0; i < particles.Length; i++)
                buffer[i] = particles[i].ToFfi();
            return _native.SetParticles(buffer.AsSpan(0, particles.Length));
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
    }
}
