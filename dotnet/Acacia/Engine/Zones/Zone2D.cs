#nullable enable

using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Zones;

/// <summary>
/// The 2D counterpart of <see cref="Zone3D"/>: a region that overrides engine
/// settings near a 2D point. It shares <see cref="ZoneProfileAsset"/>s and zone
/// layers with <see cref="Zone3D"/>, and only 2D evaluation sees it.
/// </summary>
public sealed partial class Zone2D : Component2D
{
    internal Zone2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>The region this zone covers, placed by the node's transform.</summary>
    public ZoneShape2D Shape
    {
        get => DecodeShape(ReadHeaderAndPoints(out var data), data);
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            value.Validate();
            FfiZone2D data = ReadHeader();
            WriteShape(data, value);
        }
    }

    /// <summary>Zones apply in ascending priority, so a higher priority wins.</summary>
    public int Priority
    {
        get => ReadHeader().Priority;
        set
        {
            Vector2[] points = ReadHeaderAndPoints(out FfiZone2D data);
            data.Priority = value;
            WriteData(data, points);
        }
    }

    /// <summary>
    /// The distance outside the shape over which the zone fades out. Zero is
    /// a hard edge; a global zone has no edge.
    /// </summary>
    public float BlendDistance
    {
        get => ReadHeader().BlendDistance;
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            Vector2[] points = ReadHeaderAndPoints(out FfiZone2D data);
            data.BlendDistance = value;
            WriteData(data, points);
        }
    }

    /// <summary>
    /// How the zone fades across <see cref="BlendDistance"/>: a curve over
    /// [0, 1], from the shape's edge at 0 to the blend distance at 1, giving
    /// the share of <see cref="Weight"/> that applies there, clamped to
    /// [0, 1]. Null fades linearly from full weight to none.
    /// </summary>
    public Curve<float>? Falloff
    {
        get => ZoneInterop.ReadFalloff(Entity, NativeMethods.acacia_zone2d_get_falloff, FailureMessage);
        set =>
            ZoneInterop.WriteFalloff(
                Entity,
                value,
                NativeMethods.acacia_zone2d_set_falloff,
                nameof(Zone2D),
                FailureMessage
            );
    }

    /// <summary>How strongly the zone applies, in [0, 1].</summary>
    public float Weight
    {
        get => ReadHeader().Weight;
        set
        {
            RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            Vector2[] points = ReadHeaderAndPoints(out FfiZone2D data);
            data.Weight = value;
            WriteData(data, points);
        }
    }

    /// <summary>The zone layers this zone is on. A query only sees zones on the layers it asks for.</summary>
    public ZoneLayerMask Layers
    {
        get => ReadHeader().Layers;
        set
        {
            Vector2[] points = ReadHeaderAndPoints(out FfiZone2D data);
            data.Layers = value;
            WriteData(data, points);
        }
    }

    /// <summary>The overrides this zone applies. Empty is a zone without overrides.</summary>
    public AssetRef<ZoneProfileAsset> Profile
    {
        get => AssetRef<ZoneProfileAsset>.From(ReadHeader().Profile.ToGuid());
        set
        {
            Vector2[] points = ReadHeaderAndPoints(out FfiZone2D data);
            data.Profile = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data, points);
        }
    }

    /// <summary>Validate this zone's shape and falloff fields.</summary>
    public void Validate()
    {
        Vector2[] points = ReadHeaderAndPoints(out FfiZone2D data);
        DecodeShape(points, data).Validate();
        if (!float.IsFinite(data.BlendDistance) || data.BlendDistance < 0f)
        {
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                "BlendDistance must be finite and not negative.",
                typeName: nameof(Zone2D),
                field: "blend_distance"
            );
        }
        if (!float.IsFinite(data.Weight) || data.Weight < 0f || data.Weight > 1f)
        {
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                "Weight must be finite and in [0, 1].",
                typeName: nameof(Zone2D),
                field: "weight"
            );
        }
        ZoneInterop.RequireFalloff(Falloff, nameof(Zone2D));
    }

    private const string FailureMessage = "Native Zone2D call failed";

    private FfiZone2D ReadHeader() =>
        ZoneInterop.ReadHeader<FfiZone2D>(Entity, NativeMethods.acacia_zone2d_get, FailureMessage);

    private Vector2[] ReadHeaderAndPoints(out FfiZone2D data)
    {
        data = ReadHeader();
        if (data.Shape != FfiZoneShape2D.Polygon)
            return Array.Empty<Vector2>();
        return ZoneInterop.ReadPoints<Vector2>(
            Entity,
            data.Revision,
            data.PointCount,
            NativeMethods.acacia_zone2d_get_points,
            FailureMessage
        );
    }

    private static ZoneShape2D DecodeShape(Vector2[] points, FfiZone2D data) =>
        data.Shape switch
        {
            FfiZoneShape2D.Global => new ZoneShape2D.Global(),
            FfiZoneShape2D.Rect => new ZoneShape2D.Rect(new Vector2(data.Size.X, data.Size.Y)),
            FfiZoneShape2D.Circle => new ZoneShape2D.Circle(data.Radius),
            FfiZoneShape2D.Capsule => new ZoneShape2D.Capsule(data.Radius, data.HalfHeight),
            FfiZoneShape2D.Polygon => new ZoneShape2D.Polygon(points),
            _ => throw new ZoneException(
                ZoneErrorCode.InvalidShape,
                "Unsupported 2D zone shape tag.",
                typeName: nameof(Zone2D),
                field: "shape"
            ),
        };

    private void WriteShape(FfiZone2D data, ZoneShape2D shape)
    {
        data.Size = default;
        data.Radius = 0f;
        data.HalfHeight = 0f;
        data.PointCount = 0;
        ReadOnlySpan<Vector2> points = ReadOnlySpan<Vector2>.Empty;
        switch (shape)
        {
            case ZoneShape2D.Global:
                data.Shape = FfiZoneShape2D.Global;
                break;
            case ZoneShape2D.Rect rect:
                data.Shape = FfiZoneShape2D.Rect;
                data.Size = new Vec2 { X = rect.Size.X, Y = rect.Size.Y };
                break;
            case ZoneShape2D.Circle circle:
                data.Shape = FfiZoneShape2D.Circle;
                data.Radius = circle.Radius;
                break;
            case ZoneShape2D.Capsule capsule:
                data.Shape = FfiZoneShape2D.Capsule;
                data.Radius = capsule.Radius;
                data.HalfHeight = capsule.HalfHeight;
                break;
            case ZoneShape2D.Polygon polygon:
                data.Shape = FfiZoneShape2D.Polygon;
                points = polygon.PointSpan;
                data.PointCount = (uint)points.Length;
                break;
            default:
                throw new ZoneException(
                    ZoneErrorCode.InvalidShape,
                    "Unsupported 2D zone shape.",
                    typeName: nameof(Zone2D),
                    field: "shape"
                );
        }
        WriteData(data, points);
    }

    private void WriteData(FfiZone2D data, ReadOnlySpan<Vector2> points) =>
        ZoneInterop.WriteData(Entity, data, points, NativeMethods.acacia_zone2d_set, FailureMessage);
}
