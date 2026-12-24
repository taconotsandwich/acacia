using System.Numerics;
using Acacia.Engine.Particles;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// Plays a <see cref="ParticleEffectAsset"/> on a 3D node: the parent of
/// <see cref="CpuParticleSystem3D"/> and <see cref="GpuParticleSystem3D"/>.
/// </summary>
/// <remarks>
/// <para>
/// What the system emits and how its particles behave and draw lives on the
/// effect asset. A particle system carries the per-instance settings (effect,
/// seed, particle cap, playback speed, draw order), the playback state and the
/// effect's named <see cref="Parameters"/>. Which component a node has decides
/// where its particles simulate: only a <see cref="CpuParticleSystem3D"/> gives
/// access to the live particles.
/// </para>
/// <para>
/// A node plays at most one 3D particle system. A lookup or a component
/// reference field typed <see cref="ParticleSystem3D"/> accepts either kind;
/// <see cref="Of"/> returns the one on a node.
/// </para>
/// <para>
/// Particles draw for the cameras that see the node's
/// <see cref="RenderLayers"/>. Death, collision and finished events arrive as
/// <see cref="ParticleDeathEvent3D"/>, <see cref="ParticleCollisionEvent3D"/> and
/// <see cref="ParticleSystemFinishedEvent3D"/>.
/// </para>
/// </remarks>
public abstract partial class ParticleSystem3D : Component3D
{
    internal ParticleSystem3D(Entity entity, byte backend, string typeName)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
        Native = new ParticleSystemNative3D(entity, backend, typeName);
    }

    private protected ParticleSystemNative3D Native { get; }

    /// <summary>The particle system on <paramref name="entity"/>, CPU or GPU.</summary>
    /// <exception cref="InvalidOperationException">The entity has no 3D particle system.</exception>
    public static ParticleSystem3D Of(Entity entity) =>
        ComponentRegistry.TryGet<ParticleSystem3D>(entity, out var system)
            ? system!
            : throw new InvalidOperationException(
                "Entity has neither a CpuParticleSystem3D nor a GpuParticleSystem3D component."
            );

    // -- Authored settings -------------------------------------------------

    /// <summary>The effect the system plays.</summary>
    /// <remarks>
    /// <see cref="AssetRef{T}.Empty"/> when the system names no effect; a
    /// system without an effect spawns nothing. Assign
    /// <see cref="AssetRef{T}.Empty"/> to clear it.
    /// </remarks>
    public AssetRef<ParticleEffectAsset> Effect
    {
        get => Native.Effect;
        set => Native.Effect = value;
    }

    /// <summary>
    /// Where the particles simulate: <see cref="ParticleBackend.Cpu"/> for a
    /// <see cref="CpuParticleSystem3D"/>, <see cref="ParticleBackend.Gpu"/> for a
    /// <see cref="GpuParticleSystem3D"/>.
    /// </summary>
    public abstract ParticleBackend Backend { get; }

    /// <summary>The random seed; see <see cref="SeedMode"/>.</summary>
    public ulong Seed
    {
        get => Native.Seed;
        set => Native.Seed = value;
    }

    /// <summary>Whether every play replays <see cref="Seed"/> or draws a new seed.</summary>
    public ParticleSeedMode SeedMode
    {
        get => Native.SeedMode;
        set => Native.SeedMode = value;
    }

    /// <summary>
    /// The most particles the system spawns up to. <c>0</c> (the default) takes
    /// the cap from the effect. Raising it while playing keeps every live
    /// particle; lowering it kills none, and nothing spawns until fewer are
    /// alive than the new cap.
    /// </summary>
    public int MaxParticles
    {
        get => Native.MaxParticles;
        set => Native.MaxParticles = value;
    }

    /// <summary>Whether a new system starts playing on its own.</summary>
    public bool AutoPlay
    {
        get => Native.AutoPlay;
        set => Native.AutoPlay = value;
    }

    /// <summary>
    /// How fast the system's time runs relative to the frame's: <c>1</c> is
    /// real time, <c>0</c> freezes it. Finite and not negative.
    /// </summary>
    public float SimulationSpeed
    {
        get => Native.SimulationSpeed;
        set => Native.SimulationSpeed = value;
    }

    /// <summary>The sort layer the system draws in among the others: a lower layer draws first.</summary>
    public SortLayer SortLayer
    {
        get => Native.SortLayer;
        set => Native.SortLayer = value;
    }

    /// <summary>
    /// Where the system draws within its <see cref="SortLayer"/>: lower draws
    /// first, so a higher order shows on top. Camera-distance sorting only
    /// applies between systems of the same layer and order.
    /// </summary>
    public SortOrder SortOrder
    {
        get => Native.SortOrder;
        set => Native.SortOrder = value;
    }

    /// <summary>The name of the clock that drives the system (<c>"game"</c> by default).</summary>
    /// <remarks>
    /// The system advances by that clock's scaled frame time, multiplied by
    /// <see cref="SimulationSpeed"/>.
    /// </remarks>
    public string Clock
    {
        get => Native.Clock;
        set => Native.Clock = value;
    }

    /// <summary>What happens to the node once the system finishes.</summary>
    public ParticleFinishedAction FinishedAction
    {
        get => Native.FinishedAction;
        set => Native.FinishedAction = value;
    }

    /// <summary>The render layers of the system's node; cameras outside them do not draw it.</summary>
    public RenderLayerMask RenderLayers
    {
        get => Node.RenderLayers;
        set => Node.RenderLayers = value;
    }

    // -- State ---------------------------------------------------------------

    /// <summary>The playback state.</summary>
    public ParticleSystemState State => Native.State;

    /// <summary>Whether the system is <see cref="ParticleSystemState.Playing"/>.</summary>
    public bool IsPlaying => State == ParticleSystemState.Playing;

    /// <summary>Whether the system is <see cref="ParticleSystemState.Paused"/>.</summary>
    public bool IsPaused => State == ParticleSystemState.Paused;

    /// <summary>Whether the system is <see cref="ParticleSystemState.Stopped"/>.</summary>
    public bool IsStopped => State == ParticleSystemState.Stopped;

    /// <summary>Whether the effect's own emission still releases particles (queued emits aside).</summary>
    public bool IsEmitting => Native.IsEmitting;

    /// <summary>Whether the system has anything left: it is not stopped. A paused system is alive.</summary>
    public new bool IsAlive => Native.IsAlive;

    /// <summary>The number of live particles, sub-emitters' excluded.</summary>
    /// <remarks>
    /// On a <see cref="GpuParticleSystem3D"/> this is the device's count as of its
    /// latest readback, a few frames behind (and <c>0</c> on the web).
    /// </remarks>
    public int ParticleCount => Native.ParticleCount;

    /// <summary>Particles queued by <c>Emit</c> and not yet spawned.</summary>
    public int PendingEmit => Native.PendingEmit;

    /// <summary>
    /// The live particles of every sub-emitter, the system's own
    /// <see cref="ParticleCount"/> excluded.
    /// </summary>
    public int SubEmitterParticleCount => Native.SubEmitterParticleCount;

    /// <summary>Seconds simulated since playback started, the start delay included.</summary>
    public float PlaybackTime => Native.PlaybackTime;

    /// <summary>The effect's named parameters, overridden for this system.</summary>
    public ParticleParameters Parameters => new(Native);

    // -- Playback ------------------------------------------------------------

    /// <summary>
    /// Start from the beginning (when stopped), resume (when paused) or start
    /// emitting again (when finishing; the live particles stay).
    /// </summary>
    public void Play() => Native.Play();

    /// <summary>Freeze the system, keeping its particles.</summary>
    public void Pause() => Native.Pause();

    /// <summary>Stop emitting.</summary>
    /// <param name="behavior">
    /// Whether the live particles finish their lifetimes (the default) or are
    /// removed at once.
    /// </param>
    public void Stop(ParticleStopBehavior behavior = ParticleStopBehavior.StopEmitting) => Native.Stop(behavior);

    /// <summary>Remove every particle and play again from the beginning.</summary>
    /// <param name="keepSeed">
    /// Replay the previous play's particles; otherwise a
    /// <see cref="ParticleSeedMode.Random"/> system draws a new seed.
    /// </param>
    public void Restart(bool keepSeed = false) => Native.Restart(keepSeed);

    /// <summary>
    /// Remove every live particle (sub-emitters' included), queued emit and
    /// queued <see cref="Simulate"/>, without changing the playback state.
    /// </summary>
    public void Clear() => Native.Clear();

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
    public void Simulate(float seconds, bool restart = true) => Native.Simulate(seconds, restart);

    /// <summary>
    /// Advance the system now by <paramref name="deltaTime"/> seconds of frame
    /// time with <paramref name="effect"/>, the emitter at
    /// <paramref name="position"/>, oriented by <paramref name="rotation"/>:
    /// the standalone step, for driving a system outside the engine's simulate
    /// systems.
    /// </summary>
    /// <param name="effect">The effect to run; it must already be loaded.</param>
    /// <param name="deltaTime">
    /// Seconds of frame time, scaled by <see cref="SimulationSpeed"/>; finite and
    /// not negative.
    /// </param>
    /// <remarks>
    /// The step runs at full level of detail, always in view, with no global
    /// budget, no collision, no mesh data and no sub-emitters, and compiles
    /// <paramref name="effect"/> on every call. A GPU system only records the
    /// step for the engine's render systems to run.
    /// </remarks>
    public void SimulateStep(
        AssetRef<ParticleEffectAsset> effect,
        float deltaTime,
        Vector3 position,
        Quaternion rotation
    ) => Native.SimulateStep(effect, deltaTime, position, rotation);

    // -- Emission ------------------------------------------------------------

    /// <summary>
    /// Queue <paramref name="count"/> particles for the next update, spawned
    /// like the effect's own emission (up to the particle cap).
    /// </summary>
    /// <remarks>
    /// A stopped system runs without emitting of its own and finishes once the
    /// particles die.
    /// </remarks>
    public void Emit(int count) => Native.Emit(count);

    /// <summary>
    /// Queue <paramref name="count"/> particles for the next update with
    /// <paramref name="overrides"/> replacing their spawn position, velocity or
    /// start values.
    /// </summary>
    public void Emit(int count, in ParticleEmitParams3D overrides) => Native.Emit(count, overrides.ToFfi());
}
