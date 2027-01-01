using System.Buffers;
using System.Runtime.InteropServices;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Particles;

/// <summary>
/// The native calls shared by the particle systems of one dimension: each
/// dimension's ABI (<c>acacia_particle_system2d_*</c> or
/// <c>acacia_particle_system3d_*</c>) names the component by its backend code.
/// </summary>
internal abstract class ParticleSystemNative
{
    /// <summary>The ABI backend code of a CPU particle system.</summary>
    internal const byte Cpu = 1;

    /// <summary>The ABI backend code of a GPU particle system.</summary>
    internal const byte Gpu = 2;

    /// <summary>The ABI event dimension code of a 2D particle system.</summary>
    internal const byte Dimension2D = 1;

    /// <summary>The ABI event dimension code of a 3D particle system.</summary>
    internal const byte Dimension3D = 2;

    private readonly Entity _entity;
    private readonly byte _backend;
    private readonly string _typeName;

    private protected ParticleSystemNative(Entity entity, byte backend, string typeName)
    {
        _entity = entity;
        _backend = backend;
        _typeName = typeName;
    }

    private protected Entity Entity => _entity;
    private protected byte Backend => _backend;
    internal string TypeName => _typeName;

    // -- Native calls --------------------------------------------------------

    internal abstract StatusCode NativeGet(nint data);
    internal abstract StatusCode NativeSet(nint data);
    internal abstract StatusCode NativeGetStatus(nint status);
    internal abstract StatusCode NativePlay();
    internal abstract StatusCode NativePause();
    internal abstract StatusCode NativeStop(byte behavior);
    internal abstract StatusCode NativeRestart(byte keepSeed);
    internal abstract StatusCode NativeClear();
    internal abstract StatusCode NativeSimulate(float seconds, byte restart);
    internal abstract StatusCode NativeEmit(uint count);
    internal abstract StatusCode NativeEmitWith(uint count, nint overrides);
    internal abstract StatusCode NativeSetParameter(nint name, int length, nint value);
    internal abstract StatusCode NativeGetParameter(nint name, int length, nint value);
    internal abstract StatusCode NativeHasParameter(nint name, int length, nint has);
    internal abstract StatusCode NativeResetParameter(nint name, int length, nint removed);
    internal abstract StatusCode NativeClearParameters();
    internal abstract StatusCode NativeGetClock(nint buffer, int capacity, nint length);
    internal abstract StatusCode NativeSetClock(nint name, int length);
    internal abstract StatusCode NativeGetParticles(nint destination, int capacity, nint live);
    internal abstract StatusCode NativeSetParticles(nint particles, int count, nint written);

    // -- Authored fields ---------------------------------------------------

    internal AssetRef<ParticleEffectAsset> Effect
    {
        get
        {
            Guid id = Read().Effect.ToGuid();
            return id == Guid.Empty ? AssetRef<ParticleEffectAsset>.Empty : AssetRef<ParticleEffectAsset>.From(id);
        }
        set
        {
            FfiParticleSystem data = Read();
            data.Effect = FfiAssetRef.FromGuid(value.Id.Value);
            Write(data);
        }
    }

    internal ulong Seed
    {
        get => Read().Seed;
        set
        {
            FfiParticleSystem data = Read();
            data.Seed = value;
            Write(data);
        }
    }

    internal ParticleSeedMode SeedMode
    {
        get => ReadEnum((ParticleSeedMode)Read().SeedMode, "SeedMode");
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiParticleSystem data = Read();
            data.SeedMode = (byte)value;
            Write(data);
        }
    }

    internal int MaxParticles
    {
        get => ToInt(Read().MaxParticles, "MaxParticles");
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "MaxParticles cannot be negative.");
            FfiParticleSystem data = Read();
            data.MaxParticles = (uint)value;
            Write(data);
        }
    }

    internal bool AutoPlay
    {
        get => RuntimeReferenceGuards.ReadBoolByte(Read().AutoPlay, $"{_typeName}.AutoPlay");
        set
        {
            FfiParticleSystem data = Read();
            data.AutoPlay = value ? (byte)1 : (byte)0;
            Write(data);
        }
    }

    internal float SimulationSpeed
    {
        get => Read().SimulationSpeed;
        set
        {
            ParticleSystemException.RequireNonNegative(
                value,
                ParticleSystemError.SimulationSpeedOutOfRange,
                "SimulationSpeed"
            );
            FfiParticleSystem data = Read();
            data.SimulationSpeed = value;
            Write(data);
        }
    }

    internal SortLayer SortLayer
    {
        get => new(Read().SortLayer);
        set
        {
            FfiParticleSystem data = Read();
            data.SortLayer = value.Index;
            Write(data);
        }
    }

    internal SortOrder SortOrder
    {
        get => new(Read().SortOrder);
        set
        {
            FfiParticleSystem data = Read();
            data.SortOrder = value.Value;
            Write(data);
        }
    }

    internal ParticleFinishedAction FinishedAction
    {
        get => ReadEnum((ParticleFinishedAction)Read().FinishedAction, "FinishedAction");
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiParticleSystem data = Read();
            data.FinishedAction = (byte)value;
            Write(data);
        }
    }

    internal ClockId Clock
    {
        get =>
            new(
                ClockNameCodec.ReadClockName(
                    (buffer, capacity, length) => NativeGetClock(buffer, capacity, length),
                    Check
                )
            );
        set =>
            ClockNameCodec.WriteClockName(
                value.ToString(),
                allowEmpty: false,
                (name, length) => NativeSetClock(name, length),
                Check
            );
    }

    // -- Runtime state -----------------------------------------------------

    internal unsafe FfiParticleSystemStatus Status()
    {
        FfiParticleSystemStatus status;
        Check(NativeGetStatus((nint)(&status)));
        return status;
    }

    internal ParticleSystemState State => ReadEnum((ParticleSystemState)Status().State, "State");

    internal bool IsEmitting => RuntimeReferenceGuards.ReadBoolByte(Status().Emitting, $"{_typeName}.IsEmitting");

    internal int ParticleCount => ToInt(Status().ParticleCount, "ParticleCount");

    internal int PendingEmit => ToInt(Status().PendingEmit, "PendingEmit");

    internal int SubEmitterParticleCount => ToInt(Status().SubEmitterParticleCount, "SubEmitterParticleCount");

    internal float PlaybackTime => Status().PlaybackTime;

    // -- Playback ------------------------------------------------------------

    internal void Play() => Check(NativePlay());

    internal void Pause() => Check(NativePause());

    internal void Stop(ParticleStopBehavior behavior)
    {
        EnumGuards.ThrowIfUndefined(behavior, nameof(behavior));
        Check(NativeStop((byte)behavior));
    }

    internal void Restart(bool keepSeed) => Check(NativeRestart(keepSeed ? (byte)1 : (byte)0));

    internal void Clear() => Check(NativeClear());

    internal void Simulate(float seconds, bool restart)
    {
        ParticleSystemException.RequireNonNegative(seconds, ParticleSystemError.SecondsOutOfRange, nameof(seconds));
        Check(NativeSimulate(seconds, restart ? (byte)1 : (byte)0));
    }

    /// <summary>
    /// Validate a standalone step's effect and frame time, and write the
    /// effect's asset id bytes into <paramref name="idBytes"/>.
    /// </summary>
    internal static void PrepareStep(AssetRef<ParticleEffectAsset> effect, float deltaTime, Span<byte> idBytes)
    {
        if (effect.IsEmpty)
            throw new ArgumentException("The particle effect reference must not be empty.", nameof(effect));
        ParticleSystemException.RequireNonNegative(deltaTime, ParticleSystemError.SecondsOutOfRange, nameof(deltaTime));
        UuidConvert.ToBigEndian(effect.Id.Value, idBytes);
    }

    internal void Emit(int count)
    {
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Emit count cannot be negative.");
        if (count == 0)
            return;
        Check(NativeEmit((uint)count));
    }

    internal unsafe void Emit(int count, in FfiParticleEmitParams overrides)
    {
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Emit count cannot be negative.");
        if (count == 0)
            return;
        fixed (FfiParticleEmitParams* data = &overrides)
            Check(NativeEmitWith((uint)count, (nint)data));
    }

    // -- Particle access -----------------------------------------------------

    /// <summary>Copy up to <paramref name="destination"/>'s length of live particles.</summary>
    /// <returns>The live particle count, which may exceed the destination's length.</returns>
    internal unsafe int GetParticles(Span<FfiParticle> destination)
    {
        int live;
        fixed (FfiParticle* data = destination)
        {
            Check(NativeGetParticles((nint)data, destination.Length, (nint)(&live)));
        }
        if (live < 0)
            throw new InvalidOperationException($"Native {_typeName} returned a negative particle count.");
        return live;
    }

    internal delegate T FromFfiParticle<out T>(in FfiParticle particle);

    internal delegate FfiParticle ToFfiParticle<T>(in T particle);

    /// <summary>Copy up to <paramref name="destination"/>'s length of live particles.</summary>
    /// <returns>The live particle count, which may exceed the destination's length.</returns>
    internal int GetParticles<T>(Span<T> destination, FromFfiParticle<T> fromFfi)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(destination.Length);
        try
        {
            int live = GetParticles(buffer.AsSpan(0, destination.Length));
            int copied = Math.Min(live, destination.Length);
            for (int i = 0; i < copied; i++)
                destination[i] = fromFfi(in buffer[i]);
            return live;
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
    }

    /// <summary>Clear <paramref name="destination"/> and fill it with every live particle.</summary>
    /// <returns>The live particle count, the list's new length.</returns>
    internal int GetParticles<T>(List<T> destination, FromFfiParticle<T> fromFfi)
    {
        ArgumentNullException.ThrowIfNull(destination);
        int live = GetParticles(Span<FfiParticle>.Empty);
        CollectionsMarshal.SetCount(destination, live);
        int copied = Math.Min(GetParticles(CollectionsMarshal.AsSpan(destination), fromFfi), live);
        CollectionsMarshal.SetCount(destination, copied);
        return copied;
    }

    internal int SetParticles<T>(ReadOnlySpan<T> particles, ToFfiParticle<T> toFfi)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(particles.Length);
        try
        {
            for (int i = 0; i < particles.Length; i++)
                buffer[i] = toFfi(in particles[i]);
            return SetParticles(buffer.AsSpan(0, particles.Length));
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
    }

    /// <summary>Replace the live particles.</summary>
    /// <returns>How many particles the system kept.</returns>
    internal unsafe int SetParticles(ReadOnlySpan<FfiParticle> particles)
    {
        int written;
        fixed (FfiParticle* data = particles)
        {
            Check(NativeSetParticles((nint)data, particles.Length, (nint)(&written)));
        }
        return written;
    }

    // -- Errors --------------------------------------------------------------

    internal void Check(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Native {_typeName} call failed", status));
    }

    private unsafe FfiParticleSystem Read()
    {
        FfiParticleSystem data;
        Check(NativeGet((nint)(&data)));
        return data;
    }

    private unsafe void Write(FfiParticleSystem data) => Check(NativeSet((nint)(&data)));

    private TEnum ReadEnum<TEnum>(TEnum value, string property)
        where TEnum : struct, Enum
    {
        if (!EnumGuards.IsDefined(value))
            throw new InvalidOperationException($"Native {_typeName}.{property} returned an unknown value {value}.");
        return value;
    }

    private int ToInt(uint value, string property)
    {
        if (value > int.MaxValue)
            throw new InvalidOperationException(
                $"Native {_typeName}.{property} returned a value outside the managed range."
            );
        return (int)value;
    }
}
