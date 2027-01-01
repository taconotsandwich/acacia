#nullable enable

using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// A box of light probes on a uniform grid. The baked probes light surfaces and dynamic objects
/// inside the box with indirect diffuse light. The box is centred on its node and turns with the
/// node's rotation; the node's scale does not apply.
/// </summary>
public sealed partial class ProbeVolume : Component3D
{
    /// <summary>The most probes along one axis of a probe volume.</summary>
    public static int MaxProbesPerAxis => 64;

    internal ProbeVolume(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiProbeVolume ReadData()
    {
        FfiProbeVolume data;
        ThrowIfFailed(NativeMethods.acacia_probe_volume_get(Entity, (nint)(&data)));
        return data;
    }

    public ProbeVolumeMode Mode => ReadData().Mode;

    /// <summary>Full box dimensions in metres.</summary>
    public Vector3 Size
    {
        get
        {
            var data = ReadData();
            return new(data.SizeX, data.SizeY, data.SizeZ);
        }
    }

    /// <summary>The distance between neighbouring probes the grid aims for, in metres.</summary>
    public float Spacing => ReadData().Spacing;

    /// <summary>The depth inside the box over which the volume fades out, in metres.</summary>
    public float BlendDistance
    {
        get => ReadData().BlendDistance;
        set =>
            Light3DException.ThrowIfFailed(
                NativeMethods.acacia_probe_volume_set_blend_distance(Entity, value),
                "Native ProbeVolume call failed"
            );
    }

    /// <summary>Where volumes overlap, the one with the higher priority wins.</summary>
    public int Priority
    {
        get => ReadData().Priority;
        set =>
            Light3DException.ThrowIfFailed(
                NativeMethods.acacia_probe_volume_set_priority(Entity, value),
                "Native ProbeVolume call failed"
            );
    }

    /// <summary>The probes along each axis: one on each face of the box and the spacing rounded to fit.</summary>
    public Vector3Int ProbeCounts
    {
        get
        {
            var data = ReadData();
            return new Vector3Int((int)data.CountX, (int)data.CountY, (int)data.CountZ);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native ProbeVolume call failed", status));
    }
}
