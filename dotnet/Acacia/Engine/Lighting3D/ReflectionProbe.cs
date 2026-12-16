#nullable enable

using System.Numerics;

namespace Acacia.Engine.Lighting3D;

public sealed partial class ReflectionProbe : Component3D
{
    internal ReflectionProbe(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    private unsafe FfiReflectionProbe ReadData()
    {
        FfiReflectionProbe data;
        ThrowIfFailed(NativeMethods.acacia_reflection_probe_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiReflectionProbe data) =>
        ThrowIfFailed(NativeMethods.acacia_reflection_probe_set(Entity.Inner, (nint)(&data)));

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
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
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
            RuntimeReferenceGuards.RequirePositive(value.X, nameof(value));
            RuntimeReferenceGuards.RequirePositive(value.Y, nameof(value));
            RuntimeReferenceGuards.RequirePositive(value.Z, nameof(value));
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
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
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
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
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

    public int Importance
    {
        get => ReadData().Importance;
        set
        {
            var data = ReadData();
            data.Importance = value;
            WriteData(data);
        }
    }

    public uint CullingMask
    {
        get => ReadData().CullingMask;
        set
        {
            var data = ReadData();
            data.CullingMask = value;
            WriteData(data);
        }
    }

    public void RequestCapture() => ThrowIfFailed(NativeMethods.acacia_reflection_probe_request_capture(Entity.Inner));

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native ReflectionProbe call failed", status));
    }
}
