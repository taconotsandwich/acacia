namespace Acacia.Engine;

/// <summary>
/// A 3D particle emitter (the <c>acacia-vfx</c> <c>ParticleEmitter</c> component).
/// </summary>
/// <remarks>
/// <para>
/// Emitter behavior — spawn rate, speed/lifetime ranges, shape, modifiers, and
/// render/sort mode — lives on the referenced <see cref="ParticleEffect"/>
/// asset, not on this component. The emitter only carries the per-instance
/// authored fields (effect reference, backend, seed, particle cap, auto-play)
/// plus the playback state machine. See the particle spec section 13.
/// </para>
/// </remarks>
public sealed partial class ParticleSystem3D : Component3D
{
    internal ParticleSystem3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The effect asset that describes this emitter's behavior.</summary>
    public AssetRef<ParticleEffect> Effect
    {
        get => AssetRef<ParticleEffect>.From(ReadData().Effect.ToGuid());
        set
        {
            FfiParticleEmitter data = ReadData();
            data.Effect = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    /// <summary>The CPU vs GPU simulation backend for this emitter.</summary>
    public ParticleBackend Backend
    {
        get => (ParticleBackend)ReadData().Backend;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiParticleEmitter data = ReadData();
            data.Backend = (byte)value;
            WriteData(data);
        }
    }

    /// <summary>Deterministic RNG seed; a given seed replays identically.</summary>
    public ulong Seed
    {
        get => ReadData().Seed;
        set
        {
            FfiParticleEmitter data = ReadData();
            data.Seed = value;
            WriteData(data);
        }
    }

    /// <summary>Per-emitter cap on simultaneously live particles.</summary>
    /// <remarks>
    /// The native cap is an unsigned 32-bit value; the getter saturates at
    /// <see cref="int.MaxValue"/> so a cap above that range reads as the largest
    /// positive <see cref="int"/> rather than overflowing to a negative number.
    /// </remarks>
    public int MaxParticles
    {
        get => (int)Math.Min(ReadData().MaxParticles, (uint)int.MaxValue);
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "MaxParticles cannot be negative.");
            FfiParticleEmitter data = ReadData();
            data.MaxParticles = (uint)value;
            WriteData(data);
        }
    }

    /// <summary>Whether the emitter begins playing when first spawned.</summary>
    public bool AutoPlay
    {
        get => ReadData().AutoPlay != 0;
        set
        {
            FfiParticleEmitter data = ReadData();
            data.AutoPlay = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>
    /// Whether the emitter is currently emitting. For a <see cref="ParticleSystem3D"/>
    /// this gates emission through the playback state machine rather than a native
    /// per-component flag (the emitter has none): setting it to <c>false</c> calls
    /// <see cref="Stop"/> (clearing live particles) and <c>true</c> calls
    /// <see cref="Play"/>. The getter mirrors <see cref="IsPlaying"/>, so a
    /// <see cref="Pause"/>d emitter reports <c>Enabled == false</c> while keeping
    /// its live particles. Use <see cref="Play"/>/<see cref="Pause"/>/<see cref="Stop"/>
    /// directly when the distinction between paused and stopped matters.
    /// </summary>
    public override bool Enabled
    {
        get => IsPlaying;
        set
        {
            if (value)
                Play();
            else
                Stop();
        }
    }

    /// <summary>Whether the emitter is currently playing.</summary>
    public bool IsPlaying
    {
        get
        {
            unsafe
            {
                byte playing;
                ThrowIfFailed(NativeMethods.acacia_particle_emitter_is_playing(Entity.Inner, (nint)(&playing)));
                return playing != 0;
            }
        }
    }

    /// <summary>The live particle count (CPU backend).</summary>
    public int ParticleCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(NativeMethods.acacia_particle_emitter_get_particle_count(Entity.Inner, (nint)(&count)));
                return (int)count;
            }
        }
    }

    /// <summary>Transition the emitter to the playing state.</summary>
    public void Play() =>
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_play(Entity.Inner));

    /// <summary>Pause the emitter, retaining its live particles.</summary>
    public void Pause() =>
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_pause(Entity.Inner));

    /// <summary>Stop the emitter and clear all live particles.</summary>
    public void Stop() =>
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_stop(Entity.Inner));

    /// <summary>Clear particles, reset playback time, and start playing again.</summary>
    public void Restart() =>
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_restart(Entity.Inner));

    /// <summary>Queue <paramref name="count"/> particles to spawn on the next simulate step.</summary>
    public void Emit(int count)
    {
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Emit count cannot be negative.");
        if (count == 0)
            return;
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_emit(Entity.Inner, (uint)count));
    }

    /// <summary>Remove all live particles.</summary>
    public void Clear() =>
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_clear(Entity.Inner));

    // TODO(particles): SpawnRate, SpeedMin/Max, LifetimeMin/Max (spec section 13)
    // are authored on the ParticleEffect ASSET in this engine, not on the
    // emitter component. Exposing them as flat emitter properties would mutate
    // shared asset state across every emitter referencing the same effect, so
    // they are intentionally deferred until a per-emitter override path exists.
    // Likewise the Time getter/setter and per-particle span/event accessors
    // (Positions/Velocities/Ages/Lifetimes, OnParticleDeath/OnParticleCollision)
    // require FFI surface that this commit does not add.

    private unsafe FfiParticleEmitter ReadData()
    {
        FfiParticleEmitter data;
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiParticleEmitter data)
    {
        ThrowIfFailed(NativeMethods.acacia_particle_emitter_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native ParticleEmitter call failed with status {status}.");
    }
}
