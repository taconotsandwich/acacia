using System.Numerics;

namespace Acacia.Engine;

/// <summary>CPU-emitted 3D particles rendered as camera-facing quads.</summary>
public sealed partial class ParticleSystem3D : Renderer3D
{
    internal ParticleSystem3D(EntityRef entity) : base(entity) { }

    public override bool Enabled
    {
        get => ReadData().Enabled != 0;
        set
        {
            FfiParticleSystem data = ReadData();
            data.Enabled = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>The material rendered by emitted particles.</summary>
    public Material Material
    {
        get
        {
            FfiParticleSystem data = ReadData();
            var (lo, hi) = global::Acacia.Engine.Material.GuidToLoHi(data.Material.ToGuid());
            return global::Acacia.Engine.Material.Wrap(lo, hi);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            FfiParticleSystem data = ReadData();
            data.Material = FfiAssetRef.FromGuid(global::Acacia.Engine.Material.LoHiToGuid(value.IdLo, value.IdHi));
            WriteData(data);
        }
    }

    /// <summary>Whether the system emits new particles over time.</summary>
    public bool Emitting
    {
        get => ReadData().Emitting != 0;
        set
        {
            FfiParticleSystem data = ReadData();
            data.Emitting = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Whether emission restarts after <see cref="Duration"/>.</summary>
    public bool Looping
    {
        get => ReadData().Looping != 0;
        set
        {
            FfiParticleSystem data = ReadData();
            data.Looping = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Emission duration in seconds.</summary>
    public float Duration
    {
        get => ReadData().Duration;
        set
        {
            FfiParticleSystem data = ReadData();
            data.Duration = MathF.Max(0f, value);
            WriteData(data);
        }
    }

    /// <summary>Maximum live particle count.</summary>
    public uint MaxParticles
    {
        get => ReadData().MaxParticles;
        set
        {
            FfiParticleSystem data = ReadData();
            data.MaxParticles = value;
            WriteData(data);
        }
    }

    /// <summary>Particles emitted per second while emitting.</summary>
    public float EmissionRate
    {
        get => ReadData().EmissionRate;
        set
        {
            FfiParticleSystem data = ReadData();
            data.EmissionRate = MathF.Max(0f, value);
            WriteData(data);
        }
    }

    /// <summary>Initial particle lifetime in seconds.</summary>
    public float StartLifetime
    {
        get => ReadData().StartLifetime;
        set
        {
            FfiParticleSystem data = ReadData();
            data.StartLifetime = MathF.Max(0f, value);
            WriteData(data);
        }
    }

    /// <summary>Initial particle speed.</summary>
    public float StartSpeed
    {
        get => ReadData().StartSpeed;
        set
        {
            FfiParticleSystem data = ReadData();
            data.StartSpeed = value;
            WriteData(data);
        }
    }

    /// <summary>Initial particle quad size.</summary>
    public Vector2 StartSize
    {
        get
        {
            FfiParticleSystem data = ReadData();
            return new Vector2(data.StartSizeX, data.StartSizeY);
        }
        set
        {
            FfiParticleSystem data = ReadData();
            data.StartSizeX = MathF.Max(0f, value.X);
            data.StartSizeY = MathF.Max(0f, value.Y);
            WriteData(data);
        }
    }

    /// <summary>Per-second particle velocity acceleration.</summary>
    public Vector3 Gravity
    {
        get
        {
            FfiParticleSystem data = ReadData();
            return new Vector3(data.GravityX, data.GravityY, data.GravityZ);
        }
        set
        {
            FfiParticleSystem data = ReadData();
            data.GravityX = value.X;
            data.GravityY = value.Y;
            data.GravityZ = value.Z;
            WriteData(data);
        }
    }

    /// <summary>Coarse draw ordering layer. Higher layers render after lower layers.</summary>
    public byte SortingLayer
    {
        get => ReadData().SortLayer;
        set
        {
            FfiParticleSystem data = ReadData();
            data.SortLayer = value;
            WriteData(data);
        }
    }

    /// <summary>Draw ordering value within <see cref="SortingLayer"/>.</summary>
    public ushort SortingOrder
    {
        get => ReadData().SortOrder;
        set
        {
            FfiParticleSystem data = ReadData();
            data.SortOrder = value;
            WriteData(data);
        }
    }

    /// <summary>Current live particle count.</summary>
    public uint ParticleCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(NativeMethods.acacia_particle_system_get_particle_count(Entity.Inner, (nint)(&count)));
                return count;
            }
        }
    }

    /// <summary>Emit particles immediately.</summary>
    public void Emit(uint count) =>
        ThrowIfFailed(NativeMethods.acacia_particle_system_emit(Entity.Inner, count));

    /// <summary>Remove all live particles.</summary>
    public void Clear() =>
        ThrowIfFailed(NativeMethods.acacia_particle_system_clear(Entity.Inner));

    private unsafe FfiParticleSystem ReadData()
    {
        FfiParticleSystem data;
        ThrowIfFailed(NativeMethods.acacia_particle_system_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiParticleSystem data)
    {
        ThrowIfFailed(NativeMethods.acacia_particle_system_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native ParticleSystem3D call failed with status {status}.");
    }
}
