using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>Provides static methods for 3D physics queries such as raycasts and overlap tests.</summary>
public static class Physics3D
{
    private static bool _debugDraw;
    private static PhysicsDebugFlags _debugFlags = PhysicsDebugFlags.ColliderShapes;

    /// <summary>Read or write the 3D gravity vector.</summary>
    public static Vector3 Gravity
    {
        get
        {
            unsafe
            {
                Vec3 gravity;
                StatusCode status = NativeMethods.acacia_physics3d_get_gravity((IntPtr)(&gravity));
                PhysicsGuards.ThrowIfFailed(status, "Failed to read Physics3D.Gravity", PhysicsException.From);
                return new Vector3(gravity.X, gravity.Y, gravity.Z);
            }
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                Vec3 gravity = ToVec3(value);
                StatusCode status = NativeMethods.acacia_physics3d_set_gravity((IntPtr)(&gravity));
                PhysicsGuards.ThrowIfFailed(status, "Failed to set Physics3D.Gravity", PhysicsException.From);
            }
        }
    }

    public static bool Raycast(
        Ray ray,
        out PhysicsHit3D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    ) => Raycast(ray.Origin, ray.Direction, out hit, maxDistance, query);

    public static unsafe bool Raycast(
        Vector3 origin,
        Vector3 direction,
        out PhysicsHit3D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    )
    {
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        FfiRaycastHit ffiHit;
        byte result = NativeMethods.acacia_physics3d_raycast(
            ffiOrigin,
            ffiDir,
            nativeMaxDistance,
            nativeQuery,
            (IntPtr)(&ffiHit)
        );
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }
        hit = default;
        return false;
    }

    public static PhysicsHit3D[] RaycastAll(
        Ray ray,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    ) => RaycastAll(ray.Origin, ray.Direction, maxDistance, query);

    public static unsafe PhysicsHit3D[] RaycastAll(
        Vector3 origin,
        Vector3 direction,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    )
    {
        int capacity = 16;
        FfiRaycastHit[] ffiHits;
        int count;

        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);

        do
        {
            ffiHits = new FfiRaycastHit[capacity];
            fixed (FfiRaycastHit* ptr = ffiHits)
            {
                count = NativeMethods.acacia_physics3d_raycast_all(
                    ffiOrigin,
                    ffiDir,
                    nativeMaxDistance,
                    nativeQuery,
                    (IntPtr)ptr,
                    capacity
                );
            }

            if (count <= capacity)
                break;

            capacity = count;
        } while (true);

        if (count <= 0)
            return Array.Empty<PhysicsHit3D>();

        var hits = new PhysicsHit3D[count];
        for (int i = 0; i < count; i++)
            hits[i] = ToPhysicsHit(ffiHits[i]);

        return hits;
    }

    public static unsafe int RaycastAll(
        Ray ray,
        Span<PhysicsHit3D> hits,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    ) => RaycastAll(ray.Origin, ray.Direction, hits, maxDistance, query);

    public static unsafe int RaycastAll(
        Vector3 origin,
        Vector3 direction,
        Span<PhysicsHit3D> hits,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    )
    {
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        Span<FfiRaycastHit> ffiHits =
            hits.Length <= 64 ? stackalloc FfiRaycastHit[hits.Length] : new FfiRaycastHit[hits.Length];

        int count;
        fixed (FfiRaycastHit* ptr = ffiHits)
        {
            count = NativeMethods.acacia_physics3d_raycast_all(
                ffiOrigin,
                ffiDir,
                nativeMaxDistance,
                nativeQuery,
                (IntPtr)ptr,
                ffiHits.Length
            );
        }

        int written = ClampNativeCount(count, hits.Length);
        for (int i = 0; i < written; i++)
            hits[i] = ToPhysicsHit(ffiHits[i]);

        return count;
    }

    public static bool SphereCast(
        Vector3 origin,
        float radius,
        Vector3 direction,
        out PhysicsHit3D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    ) =>
        Shapecast(
            origin,
            radius,
            default,
            Quaternion.Identity,
            direction,
            out hit,
            maxDistance,
            query,
            ShapeCastKind.Sphere
        );

    public static unsafe bool CapsuleCast(
        Vector3 center,
        float halfHeight,
        float radius,
        Quaternion rotation,
        Vector3 direction,
        out PhysicsHit3D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    )
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        halfHeight = PhysicsGuards.RequireNonNegative(halfHeight, nameof(halfHeight));
        radius = PhysicsGuards.RequirePositive(radius, nameof(radius));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        FfiRaycastHit ffiHit = default;
        byte result = NativeMethods.acacia_physics3d_capsulecast(
            ToVec3(center),
            halfHeight,
            radius,
            ToQuat(rotation),
            ToVec3(direction),
            nativeMaxDistance,
            nativeQuery,
            (IntPtr)(&ffiHit)
        );

        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }

        hit = default;
        return false;
    }

    public static bool BoxCast(
        Vector3 center,
        Vector3 halfExtents,
        Quaternion rotation,
        Vector3 direction,
        out PhysicsHit3D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    ) => Shapecast(center, 0f, halfExtents, rotation, direction, out hit, maxDistance, query, ShapeCastKind.Box);

    /// <summary>Cast a 3D collider shape along a direction and return the closest hit.</summary>
    public static unsafe bool ShapeCast(
        ColliderShape3D shape,
        Vector3 origin,
        Quaternion rotation,
        Vector3 direction,
        out PhysicsHit3D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter3D query = default
    )
    {
        ArgumentNullException.ThrowIfNull(shape);
        var native = shape.ToNative(nameof(shape));
        FfiColliderShape3D ffiShape = native.Shape;
        Vec3 ffiOrigin = ToVec3(origin);
        Quat ffiRotation = ToQuat(rotation);
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        FfiRaycastHit ffiHit = default;
        byte result;
        fixed (Vector3* points = native.Points)
        fixed (uint* indices = native.Indices)
        fixed (float* heights = native.Heights)
        {
            result = NativeMethods.acacia_physics3d_shapecast(
                (IntPtr)(&ffiShape),
                (IntPtr)points,
                native.Points.Length,
                (IntPtr)indices,
                native.Indices.Length,
                (IntPtr)heights,
                native.Heights.Length,
                ffiOrigin,
                ffiRotation,
                ToVec3(direction),
                nativeMaxDistance,
                nativeQuery,
                (IntPtr)(&ffiHit)
            );
        }
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }

        hit = default;
        return false;
    }

    public static bool CheckSphere(Vector3 center, float radius, PhysicsQueryFilter3D query = default)
    {
        return OverlapSphere(center, radius, query).Length > 0;
    }

    public static bool CheckCapsule(
        Vector3 center,
        float halfHeight,
        float radius,
        Quaternion rotation = default,
        PhysicsQueryFilter3D query = default
    )
    {
        return OverlapCapsule(center, halfHeight, radius, rotation, query).Length > 0;
    }

    public static bool CheckBox(
        Vector3 center,
        Vector3 halfExtents,
        Quaternion rotation = default,
        PhysicsQueryFilter3D query = default
    )
    {
        return OverlapBox(center, halfExtents, rotation, query).Length > 0;
    }

    /// <summary>Return true when any collider contains the given world-space point.</summary>
    public static bool CheckPoint(Vector3 point, PhysicsQueryFilter3D query = default)
    {
        return RawPointInside(point, ToFfiQuery(query), capacity: 1, out _).Length > 0;
    }

    public static PhysicsOverlap3D[] OverlapSphere(
        Vector3 center,
        float radius,
        PhysicsQueryFilter3D query = default
    ) =>
        OverlapArray(
            (int capacity, out int total) => RawOverlapSphere(center, radius, ToFfiQuery(query), capacity, out total)
        );

    public static PhysicsOverlap3D[] OverlapCapsule(
        Vector3 center,
        float halfHeight,
        float radius,
        Quaternion rotation = default,
        PhysicsQueryFilter3D query = default
    ) =>
        OverlapArray(
            (int capacity, out int total) =>
                RawOverlapCapsule(center, halfHeight, radius, ToQuat(rotation), ToFfiQuery(query), capacity, out total)
        );

    public static PhysicsOverlap3D[] OverlapBox(
        Vector3 center,
        Vector3 halfExtents,
        Quaternion rotation = default,
        PhysicsQueryFilter3D query = default
    ) =>
        OverlapArray(
            (int capacity, out int total) =>
                RawOverlapBox(center, halfExtents, ToQuat(rotation), ToFfiQuery(query), capacity, out total)
        );

    public static int OverlapSphere(
        Vector3 center,
        float radius,
        Span<PhysicsOverlap3D> results,
        PhysicsQueryFilter3D query = default
    ) =>
        FillOverlaps(
            results,
            RawOverlapSphere(center, radius, ToFfiQuery(query), results.Length, out int total),
            total
        );

    public static int OverlapCapsule(
        Vector3 center,
        float halfHeight,
        float radius,
        Span<PhysicsOverlap3D> results,
        Quaternion rotation = default,
        PhysicsQueryFilter3D query = default
    ) =>
        FillOverlaps(
            results,
            RawOverlapCapsule(
                center,
                halfHeight,
                radius,
                ToQuat(rotation),
                ToFfiQuery(query),
                results.Length,
                out int total
            ),
            total
        );

    public static int OverlapBox(
        Vector3 center,
        Vector3 halfExtents,
        Span<PhysicsOverlap3D> results,
        Quaternion rotation = default,
        PhysicsQueryFilter3D query = default
    ) =>
        FillOverlaps(
            results,
            RawOverlapBox(center, halfExtents, ToQuat(rotation), ToFfiQuery(query), results.Length, out int total),
            total
        );

    /// <summary>Find all entities whose colliders contain the given world-space point.</summary>
    public static PhysicsOverlap3D[] PointInside(Vector3 point, PhysicsQueryFilter3D query = default) =>
        OverlapArray((int capacity, out int total) => RawPointInside(point, ToFfiQuery(query), capacity, out total));

    /// <summary>
    /// Find all entities whose colliders contain the given world-space point, writing into the caller's span. Returns
    /// the number written.
    /// </summary>
    public static int PointInside(
        Vector3 point,
        Span<PhysicsOverlap3D> results,
        PhysicsQueryFilter3D query = default
    ) => FillOverlaps(results, RawPointInside(point, ToFfiQuery(query), results.Length, out int total), total);

    /// <summary>
    /// Compute the minimal translation that pushes a collider shape out of any colliders it currently overlaps.
    /// </summary>
    public static unsafe Vector3 Depenetration(
        ColliderShape3D shape,
        Vector3 origin,
        Quaternion rotation = default,
        float skinWidth = 0f,
        PhysicsQueryFilter3D query = default
    )
    {
        ArgumentNullException.ThrowIfNull(shape);
        var native = shape.ToNative(nameof(shape));
        FfiColliderShape3D ffiShape = native.Shape;
        Vec3 ffiOrigin = ToVec3(origin);
        Quat ffiRotation = ToQuat(rotation);
        float nativeSkinWidth = PhysicsGuards.RequireNonNegative(skinWidth, nameof(skinWidth));
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        Vec3 push;
        StatusCode status;
        fixed (Vector3* points = native.Points)
        fixed (uint* indices = native.Indices)
        fixed (float* heights = native.Heights)
        {
            status = NativeMethods.acacia_physics3d_depenetration(
                (IntPtr)(&ffiShape),
                (IntPtr)points,
                native.Points.Length,
                (IntPtr)indices,
                native.Indices.Length,
                (IntPtr)heights,
                native.Heights.Length,
                ffiOrigin,
                ffiRotation,
                nativeSkinWidth,
                nativeQuery,
                (IntPtr)(&push)
            );
        }
        PhysicsGuards.ThrowIfFailed(status, nameof(Depenetration), PhysicsException.From);
        return new Vector3(push.X, push.Y, push.Z);
    }

    /// <summary>Enable or disable physics debug visualization.</summary>
    public static bool DebugDraw
    {
        get => _debugDraw;
        set
        {
            StatusCode status = NativeMethods.acacia_physics_debug_set_enabled(value ? (byte)1 : (byte)0);
            PhysicsGuards.ThrowIfFailed(status, "Failed to set Physics3D.DebugDraw", PhysicsException.From);
            _debugDraw = value;
        }
    }

    /// <summary>Set which debug visualization categories are drawn.</summary>
    public static PhysicsDebugFlags DebugFlags
    {
        get => _debugFlags;
        set
        {
            StatusCode status = NativeMethods.acacia_physics_debug_set_flags((uint)value);
            PhysicsGuards.ThrowIfFailed(status, "Failed to set Physics3D.DebugFlags", PhysicsException.From);
            _debugFlags = value;
        }
    }

    private enum ShapeCastKind
    {
        Sphere,
        Box,
    }

    private static unsafe bool Shapecast(
        Vector3 origin,
        float radius,
        Vector3 size,
        Quaternion rotation,
        Vector3 direction,
        out PhysicsHit3D hit,
        float maxDistance,
        PhysicsQueryFilter3D query,
        ShapeCastKind kind
    )
    {
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        if (kind == ShapeCastKind.Sphere)
            radius = PhysicsGuards.RequirePositive(radius, nameof(radius));
        else
            size = PhysicsGuards.RequirePositive(size, nameof(size));

        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        FfiRaycastHit ffiHit = default;
        byte result = kind switch
        {
            ShapeCastKind.Sphere => NativeMethods.acacia_physics3d_spherecast(
                ffiOrigin,
                radius,
                ffiDir,
                nativeMaxDistance,
                nativeQuery,
                (IntPtr)(&ffiHit)
            ),
            ShapeCastKind.Box => NativeMethods.acacia_physics3d_boxcast(
                ffiOrigin,
                ToVec3(size),
                ToQuat(rotation),
                ffiDir,
                nativeMaxDistance,
                nativeQuery,
                (IntPtr)(&ffiHit)
            ),
            _ => 0,
        };
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }

        hit = default;
        return false;
    }

    private static float NormalizeMaxDistance(float maxDistance) =>
        PhysicsGuards.NormalizeMaxDistance(maxDistance, nameof(maxDistance));

    private static Vec3 ToVec3(Vector3 value)
    {
        value = PhysicsGuards.RequireFinite(value, nameof(value));
        return new Vec3
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };
    }

    private static Quat ToQuat(Quaternion value)
    {
        if (value == default)
            value = Quaternion.Identity;

        value = PhysicsGuards.RequireFinite(value, nameof(value));
        return new Quat
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
            W = value.W,
        };
    }

    private static FfiPhysicsQuery ToFfiQuery(PhysicsQueryFilter3D query)
    {
        QueryTriggerMode3D triggerMode = PhysicsGuards.RequireQueryTriggerMode3D(
            query.TriggerMode,
            nameof(query.TriggerMode)
        );
        return new FfiPhysicsQuery
        {
            LayerMask = query.LayerMaskValue,
            TriggerMode = (byte)triggerMode,
            HitBackfaces = query.HitBackfaces ? (byte)1 : (byte)0,
            HasIgnore = query.Ignore != null ? (byte)1 : (byte)0,
            Reserved = 0,
            IgnoreEntity = query.Ignore?.Inner.Bits ?? 0,
        };
    }

    private static PhysicsHit3D ToPhysicsHit(FfiRaycastHit hit) =>
        new(
            new Vector3(hit.Point.X, hit.Point.Y, hit.Point.Z),
            new Vector3(hit.Normal.X, hit.Normal.Y, hit.Normal.Z),
            hit.Distance,
            new Entity(hit.Entity)
        );

    private static unsafe Entity[] RawOverlapSphere(
        Vector3 center,
        float radius,
        FfiPhysicsQuery query,
        int capacity,
        out int total
    )
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        radius = PhysicsGuards.RequirePositive(radius, nameof(radius));
        var ffiCenter = ToVec3(center);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            total = NativeMethods.acacia_physics3d_overlap_sphere(ffiCenter, radius, query, (IntPtr)ptr, capacity);
            int written = ClampNativeCount(total, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }

        return entities;
    }

    private static unsafe Entity[] RawOverlapCapsule(
        Vector3 center,
        float halfHeight,
        float radius,
        Quat rotation,
        FfiPhysicsQuery query,
        int capacity,
        out int total
    )
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        halfHeight = PhysicsGuards.RequireNonNegative(halfHeight, nameof(halfHeight));
        radius = PhysicsGuards.RequirePositive(radius, nameof(radius));
        var ffiCenter = ToVec3(center);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            total = NativeMethods.acacia_physics3d_overlap_capsule(
                ffiCenter,
                halfHeight,
                radius,
                rotation,
                query,
                (IntPtr)ptr,
                capacity
            );
            int written = ClampNativeCount(total, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }

        return entities;
    }

    private static unsafe Entity[] RawOverlapBox(
        Vector3 center,
        Vector3 halfExtents,
        Quat rotation,
        FfiPhysicsQuery query,
        int capacity,
        out int total
    )
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        halfExtents = PhysicsGuards.RequirePositive(halfExtents, nameof(halfExtents));
        var ffiCenter = ToVec3(center);
        var ffiHalfExtents = ToVec3(halfExtents);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            total = NativeMethods.acacia_physics3d_overlap_box(
                ffiCenter,
                ffiHalfExtents,
                rotation,
                query,
                (IntPtr)ptr,
                capacity
            );
            int written = ClampNativeCount(total, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }

        return entities;
    }

    private static unsafe Entity[] RawPointInside(Vector3 point, FfiPhysicsQuery query, int capacity, out int total)
    {
        point = PhysicsGuards.RequireFinite(point, nameof(point));
        var ffiPoint = ToVec3(point);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            total = NativeMethods.acacia_physics3d_point_inside(ffiPoint, query, (IntPtr)ptr, capacity);
            int written = ClampNativeCount(total, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }

        return entities;
    }

    /// <summary>Runs an overlap query into a buffer of <paramref name="capacity"/> and reports the total.</summary>
    private delegate Entity[] RawOverlapQuery(int capacity, out int total);

    private static PhysicsOverlap3D[] OverlapArray(RawOverlapQuery rawQuery)
    {
        int capacity = 16;
        Entity[] entities;
        do
        {
            entities = rawQuery(capacity, out int total);
            if (total <= capacity)
                break;
            capacity = total;
        } while (true);

        if (entities.Length == 0)
            return Array.Empty<PhysicsOverlap3D>();

        var overlaps = new PhysicsOverlap3D[entities.Length];
        for (int i = 0; i < entities.Length; i++)
            overlaps[i] = new PhysicsOverlap3D(entities[i]);

        return overlaps;
    }

    private static int FillOverlaps(Span<PhysicsOverlap3D> results, Entity[] entities, int total)
    {
        int written = Math.Min(entities.Length, results.Length);
        for (int i = 0; i < written; i++)
            results[i] = new PhysicsOverlap3D(entities[i]);

        return total;
    }

    private static int ClampNativeCount(int count, int capacity) => Math.Clamp(count, 0, capacity);
}
