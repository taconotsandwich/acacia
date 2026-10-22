using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// The 2D counterpart of <see cref="Zone3D"/>: a region that overrides engine
/// settings near a 2D point. It shares <see cref="ZoneProfile"/>s and zone
/// layers with <see cref="Zone3D"/>, and only 2D evaluation sees it.
/// </summary>
public sealed partial class Zone2D : Component2D
{
    internal Zone2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>The region this zone covers, placed by the node's transform.</summary>
    public ZoneShape2D Shape
    {
        get => ReadData().Shape;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiZone2D data = ReadData();
            data.Shape = value;
            WriteData(data);
        }
    }

    /// <summary>The edge lengths of a <see cref="ZoneShape2D.Rect"/> zone, before the node's scale.</summary>
    public Vector2 RectSize
    {
        get
        {
            Vec2 size = ReadData().RectSize;
            return new Vector2(size.X, size.Y);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            if (value.X < 0f || value.Y < 0f)
                throw new ArgumentOutOfRangeException(nameof(value), value, "RectSize must not be negative.");
            FfiZone2D data = ReadData();
            data.RectSize = new Vec2 { X = value.X, Y = value.Y };
            WriteData(data);
        }
    }

    /// <summary>The radius of a <see cref="ZoneShape2D.Circle"/> zone, before the node's larger scale axis.</summary>
    public float CircleRadius
    {
        get => ReadData().CircleRadius;
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiZone2D data = ReadData();
            data.CircleRadius = value;
            WriteData(data);
        }
    }

    /// <summary>Zones apply in ascending priority, so a higher priority wins.</summary>
    public int Priority
    {
        get => ReadData().Priority;
        set
        {
            FfiZone2D data = ReadData();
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
            FfiZone2D data = ReadData();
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
            FfiZone2D data = ReadData();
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
            FfiZone2D data = ReadData();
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
            FfiZone2D data = ReadData();
            data.Profile = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    private unsafe FfiZone2D ReadData()
    {
        FfiZone2D data;
        ThrowIfFailed(NativeMethods.acacia_zone2d_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiZone2D data)
    {
        ThrowIfFailed(NativeMethods.acacia_zone2d_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Zone2D call failed", status));
    }
}
