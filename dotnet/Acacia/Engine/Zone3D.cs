using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// A region that overrides engine settings near a point. Each engine system
/// that consumes zones blends the overrides of every zone reaching a point,
/// in ascending <see cref="Priority"/>, into its own settings.
/// </summary>
public sealed partial class Zone3D : Component3D
{
    internal Zone3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The region this zone covers, placed by the node's transform.</summary>
    public ZoneShape3D Shape
    {
        get => ReadData().Shape;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiZone3D data = ReadData();
            data.Shape = value;
            WriteData(data);
        }
    }

    /// <summary>The edge lengths of a <see cref="ZoneShape3D.Box"/> zone, before the node's scale.</summary>
    public Vector3 BoxSize
    {
        get
        {
            Vec3 size = ReadData().BoxSize;
            return new Vector3(size.X, size.Y, size.Z);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            if (value.X < 0f || value.Y < 0f || value.Z < 0f)
                throw new ArgumentOutOfRangeException(nameof(value), value, "BoxSize must not be negative.");
            FfiZone3D data = ReadData();
            data.BoxSize = new Vec3 { X = value.X, Y = value.Y, Z = value.Z };
            WriteData(data);
        }
    }

    /// <summary>The radius of a <see cref="ZoneShape3D.Sphere"/> zone, before the node's largest scale axis.</summary>
    public float SphereRadius
    {
        get => ReadData().SphereRadius;
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiZone3D data = ReadData();
            data.SphereRadius = value;
            WriteData(data);
        }
    }

    /// <summary>Zones apply in ascending priority, so a higher priority wins.</summary>
    public int Priority
    {
        get => ReadData().Priority;
        set
        {
            FfiZone3D data = ReadData();
            data.Priority = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// The distance outside the shape over which the zone fades out. Zero is
    /// a hard edge; a global zone has no edge.
    /// </summary>
    public float BlendDistance
    {
        get => ReadData().BlendDistance;
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiZone3D data = ReadData();
            data.BlendDistance = value;
            WriteData(data);
        }
    }

    /// <summary>How strongly the zone applies, in [0, 1].</summary>
    public float Weight
    {
        get => ReadData().Weight;
        set
        {
            RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            FfiZone3D data = ReadData();
            data.Weight = value;
            WriteData(data);
        }
    }

    /// <summary>The zone layers this zone is on. A query only sees zones on the layers it asks for.</summary>
    public ZoneLayerMask Layers
    {
        get => ReadData().Layers;
        set
        {
            FfiZone3D data = ReadData();
            data.Layers = value;
            WriteData(data);
        }
    }

    /// <summary>The overrides this zone applies. Empty is a zone without overrides.</summary>
    public AssetRef<ZoneProfile> Profile
    {
        get => AssetRef<ZoneProfile>.From(ReadData().Profile.ToGuid());
        set
        {
            FfiZone3D data = ReadData();
            data.Profile = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    private unsafe FfiZone3D ReadData()
    {
        FfiZone3D data;
        ThrowIfFailed(NativeMethods.acacia_zone3d_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiZone3D data)
    {
        ThrowIfFailed(NativeMethods.acacia_zone3d_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Zone3D call failed", status));
    }
}
