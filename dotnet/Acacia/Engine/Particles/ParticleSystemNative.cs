namespace Acacia.Engine.Particles;

/// <summary>
/// The native calls shared by the four particle systems: one ABI
/// (<c>acacia_particle_system_*</c>) that names the component by its system
/// kind code.
/// </summary>
internal sealed class ParticleSystemNative
{
    /// <summary>The ABI system kind code of a <c>CpuParticleSystem2D</c>.</summary>
    internal const byte Cpu2D = 1;
    /// <summary>The ABI system kind code of a <c>CpuParticleSystem3D</c>.</summary>
    internal const byte Cpu3D = 2;
    /// <summary>The ABI system kind code of a <c>GpuParticleSystem2D</c>.</summary>
    internal const byte Gpu2D = 3;
    /// <summary>The ABI system kind code of a <c>GpuParticleSystem3D</c>.</summary>
    internal const byte Gpu3D = 4;

    /// <summary>The ABI event dimension code of a 2D particle system.</summary>
    internal const byte Dimension2D = 1;
    /// <summary>The ABI event dimension code of a 3D particle system.</summary>
    internal const byte Dimension3D = 2;

    private readonly Entity _entity;
    private readonly byte _kind;
    private readonly string _typeName;

    internal ParticleSystemNative(Entity entity, byte kind, string typeName)
    {
        _entity = entity;
        _kind = kind;
        _typeName = typeName;
    }

    internal Entity Entity => _entity;
    internal byte Kind => _kind;
    internal string TypeName => _typeName;

    // -- Authored fields ---------------------------------------------------

    internal AssetRef<ParticleEffect> Effect
    {
        get
        {
            Guid id = Read().Effect.ToGuid();
            return id == Guid.Empty ? AssetRef<ParticleEffect>.Empty : AssetRef<ParticleEffect>.From(id);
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
        Check(NativeMethods.acacia_particle_system_get_status(_entity, _kind, (nint)(&status)));
        return status;
    }

    internal ParticleSystemState State => ReadEnum((ParticleSystemState)Status().State, "State");

    internal bool IsEmitting => RuntimeReferenceGuards.ReadBoolByte(Status().Emitting, $"{_typeName}.IsEmitting");

    internal bool IsAlive => RuntimeReferenceGuards.ReadBoolByte(Status().Alive, $"{_typeName}.IsAlive");

    internal int ParticleCount => ToInt(Status().ParticleCount, "ParticleCount");

    internal int PendingEmit => ToInt(Status().PendingEmit, "PendingEmit");

    internal float PlaybackTime => Status().PlaybackTime;

    // -- Playback ------------------------------------------------------------

    internal void Play() => Check(NativeMethods.acacia_particle_system_play(_entity, _kind));

    internal void Pause() => Check(NativeMethods.acacia_particle_system_pause(_entity, _kind));

    internal void Stop(ParticleStopBehavior behavior)
    {
        EnumGuards.ThrowIfUndefined(behavior, nameof(behavior));
        Check(NativeMethods.acacia_particle_system_stop(_entity, _kind, (byte)behavior));
    }

    internal void Restart(bool keepSeed) =>
        Check(NativeMethods.acacia_particle_system_restart(_entity, _kind, keepSeed ? (byte)1 : (byte)0));

    internal void Clear() => Check(NativeMethods.acacia_particle_system_clear(_entity, _kind));

    internal void Simulate(float seconds, bool restart)
    {
        RuntimeReferenceGuards.RequireNonNegative(seconds, nameof(seconds));
        Check(NativeMethods.acacia_particle_system_simulate(_entity, _kind, seconds, restart ? (byte)1 : (byte)0));
    }

    internal void Emit(int count)
    {
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Emit count cannot be negative.");
        if (count == 0)
            return;
        Check(NativeMethods.acacia_particle_system_emit(_entity, _kind, (uint)count));
    }

    internal unsafe void Emit(int count, in FfiParticleEmitParams overrides)
    {
        if (count < 0)
            throw new ArgumentOutOfRangeException(nameof(count), count, "Emit count cannot be negative.");
        if (count == 0)
            return;
        fixed (FfiParticleEmitParams* data = &overrides)
            Check(NativeMethods.acacia_particle_system_emit_with(_entity, _kind, (uint)count, (nint)data));
    }

    // -- Particle access -----------------------------------------------------

    /// <summary>Copy up to <paramref name="destination"/>'s length of live particles.</summary>
    /// <returns>The number of particles copied.</returns>
    internal unsafe int GetParticles(Span<FfiParticle> destination)
    {
        int live;
        fixed (FfiParticle* data = destination)
        {
            Check(NativeMethods.acacia_particle_system_get_particles(
                _entity, _kind, (nint)data, destination.Length, (nint)(&live)));
        }
        if (live < 0)
            throw new InvalidOperationException($"Native {_typeName} returned a negative particle count.");
        return Math.Min(live, destination.Length);
    }

    /// <summary>Replace the live particles.</summary>
    /// <returns>How many particles the system kept.</returns>
    internal unsafe int SetParticles(ReadOnlySpan<FfiParticle> particles)
    {
        int written;
        fixed (FfiParticle* data = particles)
        {
            Check(NativeMethods.acacia_particle_system_set_particles(
                _entity, _kind, (nint)data, particles.Length, (nint)(&written)));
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
        Check(NativeMethods.acacia_particle_system_get(_entity, _kind, (nint)(&data)));
        return data;
    }

    private unsafe void Write(FfiParticleSystem data) =>
        Check(NativeMethods.acacia_particle_system_set(_entity, _kind, (nint)(&data)));

    private TEnum ReadEnum<TEnum>(TEnum value, string property) where TEnum : struct, Enum
    {
        if (!Enum.IsDefined(value))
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
}
