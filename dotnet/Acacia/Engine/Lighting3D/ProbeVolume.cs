#nullable enable

using System.Numerics;

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// A box of light probes on a uniform grid. The baked probes light surfaces and dynamic objects
/// inside the box with indirect diffuse light. The box is centred on its node and turns with the
/// node's rotation; the node's scale does not apply.
/// </summary>
public sealed partial class ProbeVolume : Component3D
{
    /// <summary>The most probes along one axis of a probe volume.</summary>
    public const uint MaxProbesPerAxis = 64;

    internal ProbeVolume(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    private unsafe FfiProbeVolume ReadData()
    {
        FfiProbeVolume data;
        ThrowIfFailed(NativeMethods.acacia_probe_volume_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiProbeVolume data) =>
        ThrowIfFailed(NativeMethods.acacia_probe_volume_set(Entity.Inner, (nint)(&data)));

    public ProbeVolumeMode Mode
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

    /// <summary>Full box dimensions in metres.</summary>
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

    /// <summary>The distance between neighbouring probes the grid aims for, in metres.</summary>
    public float Spacing
    {
        get => ReadData().Spacing;
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            var data = ReadData();
            data.Spacing = value;
            WriteData(data);
        }
    }

    /// <summary>The depth inside the box over which the volume fades out, in metres.</summary>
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

    /// <summary>Where volumes overlap, the one with the higher priority wins.</summary>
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

    /// <summary>The probes along each axis: one on each face of the box and the spacing rounded to fit.</summary>
    public (uint X, uint Y, uint Z) ProbeCounts
    {
        get
        {
            var data = ReadData();
            return ProbeCountsFor(new(data.SizeX, data.SizeY, data.SizeZ), data.Spacing);
        }
    }

    /// <summary>
    /// The probes along each axis of a box of <paramref name="size"/> metres, between 2 and
    /// <see cref="MaxProbesPerAxis"/>.
    /// </summary>
    public static (uint X, uint Y, uint Z) ProbeCountsFor(Vector3 size, float spacing) =>
        (Count(size.X / spacing), Count(size.Y / spacing), Count(size.Z / spacing));

    private static uint Count(float cells)
    {
        if (float.IsNaN(cells))
            return 2;
        double rounded = Math.Round(cells, MidpointRounding.AwayFromZero) + 1;
        return (uint)Math.Clamp(rounded, 2, MaxProbesPerAxis);
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native ProbeVolume call failed", status));
    }
}
