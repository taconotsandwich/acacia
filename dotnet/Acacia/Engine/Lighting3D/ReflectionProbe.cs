#nullable enable

using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting3D;

public sealed partial class ReflectionProbe : Component3D
{
    internal ReflectionProbe(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiReflectionProbe ReadData()
    {
        FfiReflectionProbe data;
        ThrowIfFailed(NativeMethods.acacia_reflection_probe_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiReflectionProbe data) =>
        Light3DException.ThrowIfFailed(
            NativeMethods.acacia_reflection_probe_set(Entity, (nint)(&data)),
            "Native ReflectionProbe call failed"
        );

    public ReflectionProbeMode Mode
    {
        get => ReadData().Mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.Mode = value;
            WriteData(data);
        }
    }

    public ReflectionProbeUpdate Update
    {
        get => ReadData().Update;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.Update = value;
            WriteData(data);
        }
    }

    public bool TimeSliced
    {
        get => ReadData().TimeSliced != 0;
        set
        {
            var data = ReadData();
            data.TimeSliced = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    public ReflectionProbeInfluence Influence
    {
        get => ReadData().Influence;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.Influence = value;
            WriteData(data);
        }
    }

    public Vector3 Center
    {
        get
        {
            var data = ReadData();
            return new(data.CenterX, data.CenterY, data.CenterZ);
        }
        set
        {
            var data = ReadData();
            data.CenterX = value.X;
            data.CenterY = value.Y;
            data.CenterZ = value.Z;
            WriteData(data);
        }
    }

    public Vector3 Size
    {
        get
        {
            var data = ReadData();
            return new(data.SizeX, data.SizeY, data.SizeZ);
        }
        set
        {
            var data = ReadData();
            data.SizeX = value.X;
            data.SizeY = value.Y;
            data.SizeZ = value.Z;
            WriteData(data);
        }
    }

    public float Radius
    {
        get => ReadData().Radius;
        set
        {
            var data = ReadData();
            data.Radius = value;
            WriteData(data);
        }
    }

    public float BlendDistance
    {
        get => ReadData().BlendDistance;
        set
        {
            var data = ReadData();
            data.BlendDistance = value;
            WriteData(data);
        }
    }

    public bool BoxProjection
    {
        get => ReadData().BoxProjection != 0;
        set
        {
            var data = ReadData();
            data.BoxProjection = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Where probes overlap, the one with the higher priority wins.</summary>
    public int Priority
    {
        get => ReadData().Priority;
        set
        {
            var data = ReadData();
            data.Priority = value;
            WriteData(data);
        }
    }

    public RenderLayerMask CullingMask
    {
        get => new(ReadData().CullingMask);
        set
        {
            var data = ReadData();
            if (data.CullingMask == value.Value)
                return;
            data.CullingMask = value.Value;
            WriteData(data);
        }
    }

    public void RequestCapture() =>
        Light3DException.ThrowIfFailed(
            NativeMethods.acacia_reflection_probe_request_capture(Entity),
            "Native ReflectionProbe call failed"
        );

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native ReflectionProbe call failed", status));
    }
}
