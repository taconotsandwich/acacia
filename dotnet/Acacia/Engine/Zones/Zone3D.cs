#nullable enable

using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Zones;

/// <summary>
/// A region that overrides engine settings near a point. Each engine system
/// that consumes zones blends the overrides of every zone reaching a point,
/// in ascending <see cref="Priority"/>, into its own settings.
/// </summary>
public sealed partial class Zone3D : Component3D
{
    internal Zone3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>The region this zone covers, placed by the node's transform.</summary>
    public ZoneShape3D Shape
    {
        get => DecodeShape(ReadHeaderAndPoints(out var data), data);
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            value.Validate();
            FfiZone3D data = ReadHeader();
            WriteShape(data, value);
        }
    }

    /// <summary>Zones apply in ascending priority, so a higher priority wins.</summary>
    public int Priority
    {
        get => ReadHeader().Priority;
        set
        {
            Vector3[] points = ReadHeaderAndPoints(out FfiZone3D data);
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
            Vector3[] points = ReadHeaderAndPoints(out FfiZone3D data);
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
        get => ZoneInterop.ReadFalloff(Entity, NativeMethods.acacia_zone3d_get_falloff, FailureMessage);
        set =>
            ZoneInterop.WriteFalloff(
                Entity,
                value,
                NativeMethods.acacia_zone3d_set_falloff,
                nameof(Zone3D),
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
            Vector3[] points = ReadHeaderAndPoints(out FfiZone3D data);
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
            Vector3[] points = ReadHeaderAndPoints(out FfiZone3D data);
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
            Vector3[] points = ReadHeaderAndPoints(out FfiZone3D data);
            data.Profile = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data, points);
        }
    }

    /// <summary>Validate this zone's shape and falloff fields.</summary>
    public void Validate()
    {
        Vector3[] points = ReadHeaderAndPoints(out FfiZone3D data);
        DecodeShape(points, data).Validate();
        if (!float.IsFinite(data.BlendDistance) || data.BlendDistance < 0f)
        {
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                "BlendDistance must be finite and not negative.",
                typeName: nameof(Zone3D),
                field: "blend_distance"
            );
        }
        if (!float.IsFinite(data.Weight) || data.Weight < 0f || data.Weight > 1f)
        {
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                "Weight must be finite and in [0, 1].",
                typeName: nameof(Zone3D),
                field: "weight"
            );
        }
        ZoneInterop.RequireFalloff(Falloff, nameof(Zone3D));
    }

    private const string FailureMessage = "Native Zone3D call failed";

    private FfiZone3D ReadHeader() =>
        ZoneInterop.ReadHeader<FfiZone3D>(Entity, NativeMethods.acacia_zone3d_get, FailureMessage);

    private Vector3[] ReadHeaderAndPoints(out FfiZone3D data)
    {
        data = ReadHeader();
        if (data.Shape != FfiZoneShape3D.ConvexHull)
            return Array.Empty<Vector3>();
        return ZoneInterop.ReadPoints<Vector3>(
            Entity,
            data.Revision,
            data.PointCount,
            NativeMethods.acacia_zone3d_get_points,
            FailureMessage
        );
    }

    private static ZoneShape3D DecodeShape(Vector3[] points, FfiZone3D data) =>
        data.Shape switch
        {
            FfiZoneShape3D.Global => new ZoneShape3D.Global(),
            FfiZoneShape3D.Box => new ZoneShape3D.Box(new Vector3(data.Size.X, data.Size.Y, data.Size.Z)),
            FfiZoneShape3D.Sphere => new ZoneShape3D.Sphere(data.Radius),
            FfiZoneShape3D.Capsule => new ZoneShape3D.Capsule(data.Radius, data.HalfHeight),
            FfiZoneShape3D.Cylinder => new ZoneShape3D.Cylinder(data.Radius, data.HalfHeight),
            FfiZoneShape3D.ConvexHull => new ZoneShape3D.ConvexHull(points),
            _ => throw new ZoneException(
                ZoneErrorCode.InvalidShape,
                "Unsupported 3D zone shape tag.",
                typeName: nameof(Zone3D),
                field: "shape"
            ),
        };

    private void WriteShape(FfiZone3D data, ZoneShape3D shape)
    {
        data.Size = default;
        data.Radius = 0f;
        data.HalfHeight = 0f;
        data.PointCount = 0;
        ReadOnlySpan<Vector3> points = ReadOnlySpan<Vector3>.Empty;
        switch (shape)
        {
            case ZoneShape3D.Global:
                data.Shape = FfiZoneShape3D.Global;
                break;
            case ZoneShape3D.Box box:
                data.Shape = FfiZoneShape3D.Box;
                data.Size = new Vec3
                {
                    X = box.Size.X,
                    Y = box.Size.Y,
                    Z = box.Size.Z,
                };
                break;
            case ZoneShape3D.Sphere sphere:
                data.Shape = FfiZoneShape3D.Sphere;
                data.Radius = sphere.Radius;
                break;
            case ZoneShape3D.Capsule capsule:
                data.Shape = FfiZoneShape3D.Capsule;
                data.Radius = capsule.Radius;
                data.HalfHeight = capsule.HalfHeight;
                break;
            case ZoneShape3D.Cylinder cylinder:
                data.Shape = FfiZoneShape3D.Cylinder;
                data.Radius = cylinder.Radius;
                data.HalfHeight = cylinder.HalfHeight;
                break;
            case ZoneShape3D.ConvexHull hull:
                data.Shape = FfiZoneShape3D.ConvexHull;
                points = hull.PointSpan;
                data.PointCount = (uint)points.Length;
                break;
            default:
                throw new ZoneException(
                    ZoneErrorCode.InvalidShape,
                    "Unsupported 3D zone shape.",
                    typeName: nameof(Zone3D),
                    field: "shape"
                );
        }
        WriteData(data, points);
    }

    private void WriteData(FfiZone3D data, ReadOnlySpan<Vector3> points) =>
        ZoneInterop.WriteData(Entity, data, points, NativeMethods.acacia_zone3d_set, FailureMessage);
}
