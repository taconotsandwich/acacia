using System.Buffers;
using System.Numerics;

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
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiParticleSystem data = Read();
            data.SimulationSpeed = value;
            Write(data);
        }
    }

    internal int SortingOrder
    {
        get => Read().SortingOrder;
        set
        {
            FfiParticleSystem data = Read();
            data.SortingOrder = value;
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

    // -- Runtime state -----------------------------------------------------

    internal unsafe FfiParticleSystemStatus Status()
    {
        FfiParticleSystemStatus status;
        Check(NativeGetStatus((nint)(&status)));
        return status;
    }

    internal ParticleSystemState State => ReadEnum((ParticleSystemState)Status().State, "State");

    internal bool IsEmitting => RuntimeReferenceGuards.ReadBoolByte(Status().Emitting, $"{_typeName}.IsEmitting");

    internal bool IsAlive => RuntimeReferenceGuards.ReadBoolByte(Status().Alive, $"{_typeName}.IsAlive");

    internal int ParticleCount => ToInt(Status().ParticleCount, "ParticleCount");

    internal int PendingEmit => ToInt(Status().PendingEmit, "PendingEmit");

    internal float PlaybackTime => Status().PlaybackTime;

    // -- Playback ------------------------------------------------------------

    internal void Play() => Check(NativePlay());

    internal void Pause() => Check(NativePause());

    internal void Stop(ParticleStopBehavior behavior)
    {
        EnumGuards.ThrowIfUndefined(behavior, nameof(behavior));
        Check(NativeStop((byte)behavior));
    }

    internal void Restart(bool keepSeed) =>
        Check(NativeRestart(keepSeed ? (byte)1 : (byte)0));

    internal void Clear() => Check(NativeClear());

    internal void Simulate(float seconds, bool restart)
    {
        RuntimeReferenceGuards.RequireNonNegative(seconds, nameof(seconds));
        Check(NativeSimulate(seconds, restart ? (byte)1 : (byte)0));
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
    /// <returns>The number of particles copied.</returns>
    internal unsafe int GetParticles(Span<FfiParticle> destination)
    {
        int live;
        fixed (FfiParticle* data = destination)
        {
            Check(NativeGetParticles((nint)data, destination.Length, (nint)(&live)));
        }
        if (live < 0)
            throw new InvalidOperationException($"Native {_typeName} returned a negative particle count.");
        return Math.Min(live, destination.Length);
    }

    internal delegate T FromFfiParticle<out T>(in FfiParticle particle);

    internal delegate FfiParticle ToFfiParticle<T>(in T particle);

    internal int GetParticles<T>(Span<T> destination, FromFfiParticle<T> fromFfi)
    {
        FfiParticle[] buffer = ArrayPool<FfiParticle>.Shared.Rent(destination.Length);
        try
        {
            int copied = GetParticles(buffer.AsSpan(0, destination.Length));
            for (int i = 0; i < copied; i++)
                destination[i] = fromFfi(in buffer[i]);
            return copied;
        }
        finally
        {
            ArrayPool<FfiParticle>.Shared.Return(buffer);
        }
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

    private unsafe void Write(FfiParticleSystem data) =>
        Check(NativeSet((nint)(&data)));

    private TEnum ReadEnum<TEnum>(TEnum value, string property) where TEnum : struct, Enum
    {
        if (!EnumGuards.IsDefined(value))
            throw new InvalidOperationException($"Native {_typeName}.{property} returned an unknown value {value}.");
        return value;
    }

    private int ToInt(uint value, string property)
    {
        if (value > int.MaxValue)
            throw new InvalidOperationException($"Native {_typeName}.{property} returned a value outside the managed range.");
        return (int)value;
    }
}

/// <summary>The <c>FfiParticleEmitParams.Flags</c> bits.</summary>
internal static class EmitFlags
{
    internal const uint Position = 1;
    internal const uint Velocity = 2;
    internal const uint Lifetime = 4;
    internal const uint Size = 8;
    internal const uint Rotation = 16;
    internal const uint AngularVelocity = 32;
    internal const uint Color = 64;
    internal const uint ApplyShape = 128;

    /// <summary>Copy the scalar overrides both dimensions share.</summary>
    internal static void Scalars(
        float? lifetime,
        float? size,
        float? rotation,
        float? angularVelocity,
        ref FfiParticleEmitParams data,
        ref uint flags)
    {
        if (lifetime is float seconds)
        {
            data.Lifetime = RuntimeReferenceGuards.RequirePositive(seconds, "Lifetime");
            flags |= Lifetime;
        }
        if (size is float sized)
        {
            data.Size = RuntimeReferenceGuards.RequireNonNegative(sized, "Size");
            flags |= Size;
        }
        if (rotation is float radians)
        {
            data.Rotation = RuntimeReferenceGuards.RequireFinite(radians, "Rotation");
            flags |= Rotation;
        }
        if (angularVelocity is float spin)
        {
            data.AngularVelocity = RuntimeReferenceGuards.RequireFinite(spin, "AngularVelocity");
            flags |= AngularVelocity;
        }
    }

    internal static FfiParticle PackParticle(
        Vector3 position,
        Vector3 velocity,
        Vector4 color,
        float age,
        float lifetime,
        float size,
        float rotation,
        float angularVelocity)
    {
        RuntimeReferenceGuards.RequireFinite(position, "Position");
        RuntimeReferenceGuards.RequireFinite(velocity, "Velocity");
        RuntimeReferenceGuards.RequireFinite(color, "Color");
        RuntimeReferenceGuards.RequireNonNegative(age, "Age");
        RuntimeReferenceGuards.RequireNonNegative(lifetime, "Lifetime");
        RuntimeReferenceGuards.RequireNonNegative(size, "Size");
        RuntimeReferenceGuards.RequireFinite(rotation, "Rotation");
        RuntimeReferenceGuards.RequireFinite(angularVelocity, "AngularVelocity");
        return new FfiParticle
        {
            Position = new Vec3 { X = position.X, Y = position.Y, Z = position.Z },
            Velocity = new Vec3 { X = velocity.X, Y = velocity.Y, Z = velocity.Z },
            Color = new FfiColor { R = color.X, G = color.Y, B = color.Z, A = color.W },
            Age = age,
            Lifetime = lifetime,
            Size = size,
            Rotation = rotation,
            AngularVelocity = angularVelocity,
        };
    }

    internal static FfiParticleEmitParams PackEmitParams(
        Vector3? position,
        Vector3? velocity,
        float? lifetime,
        float? size,
        float? rotation,
        float? angularVelocity,
        Vector4? color,
        bool applyShapeToPosition)
    {
        FfiParticleEmitParams data = new()
        {
            Color = new FfiColor { R = 1f, G = 1f, B = 1f, A = 1f },
        };
        uint flags = 0;
        if (position is Vector3 pos)
        {
            RuntimeReferenceGuards.RequireFinite(pos, "Position");
            data.Position = new Vec3 { X = pos.X, Y = pos.Y, Z = pos.Z };
            flags |= Position;
        }
        if (velocity is Vector3 vel)
        {
            RuntimeReferenceGuards.RequireFinite(vel, "Velocity");
            data.Velocity = new Vec3 { X = vel.X, Y = vel.Y, Z = vel.Z };
            flags |= Velocity;
        }
        Scalars(lifetime, size, rotation, angularVelocity, ref data, ref flags);
        if (color is Vector4 col)
        {
            RuntimeReferenceGuards.RequireFinite(col, "Color");
            data.Color = new FfiColor { R = col.X, G = col.Y, B = col.Z, A = col.W };
            flags |= Color;
        }
        if (applyShapeToPosition)
            flags |= ApplyShape;
        data.Flags = flags;
        return data;
    }
}
