using System.Numerics;

namespace Acacia.Engine;

/// <summary>Provides static methods for physics queries such as raycasts and overlap tests.</summary>
public static partial class Physics
{
    private static bool _debugDraw;
    private static PhysicsDebugFlags _debugFlags = PhysicsDebugFlags.ColliderShapes;

    public static Vector3 Gravity
    {
        get
        {
            unsafe
            {
                Vec3 gravity;
                if (NativeMethods.acacia_physics_get_gravity((IntPtr)(&gravity)) == StatusCode.Ok)
                    return new Vector3(gravity.X, gravity.Y, gravity.Z);
            }

            return ProjectSettings.Get<PhysicsSettings>().gravity;
        }
        set
        {
            ProjectSettings.Get<PhysicsSettings>().gravity = value;
            NativeMethods.acacia_physics_set_gravity(ToVec3(value));
        }
    }

    public static bool Raycast(
        Ray ray,
        out PhysicsHit hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default) =>
        Raycast(ray.Origin, ray.Direction, out hit, maxDistance, query);

    public static unsafe bool Raycast(
        Vector3 origin,
        Vector3 direction,
        out PhysicsHit hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default)
    {
        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        FfiRaycastHit ffiHit;
        byte result = NativeMethods.acacia_physics_raycast(
            ffiOrigin,
            ffiDir,
            NormalizeMaxDistance(maxDistance),
            ToFfiQuery(query),
            (IntPtr)(&ffiHit));
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }
        hit = default;
        return false;
    }

    public static PhysicsHit[] RaycastAll(
        Ray ray,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default) =>
        RaycastAll(ray.Origin, ray.Direction, maxDistance, query);

    public static unsafe PhysicsHit[] RaycastAll(
        Vector3 origin,
        Vector3 direction,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default)
    {
        int capacity = 16;
        FfiRaycastHit[] ffiHits;
        int count;

        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);

        do
        {
            ffiHits = new FfiRaycastHit[capacity];
            fixed (FfiRaycastHit* ptr = ffiHits)
            {
                count = NativeMethods.acacia_physics_raycast_all(
                    ffiOrigin,
                    ffiDir,
                    nativeMaxDistance,
                    nativeQuery,
                    (IntPtr)ptr,
                    capacity);
            }

            if (count < capacity)
                break;

            capacity = GrowQueryCapacity(capacity);
        }
        while (capacity > 0);

        if (count <= 0)
            return Array.Empty<PhysicsHit>();

        var hits = new PhysicsHit[count];
        for (int i = 0; i < count; i++)
            hits[i] = ToPhysicsHit(ffiHits[i]);

        return hits;
    }

    public static unsafe int Raycast(
        Ray ray,
        Span<PhysicsHit> hits,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default) =>
        Raycast(ray.Origin, ray.Direction, hits, maxDistance, query);

    public static unsafe int Raycast(
        Vector3 origin,
        Vector3 direction,
        Span<PhysicsHit> hits,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default)
    {
        if (hits.IsEmpty)
            return 0;

        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        Span<FfiRaycastHit> ffiHits = hits.Length <= 64
            ? stackalloc FfiRaycastHit[hits.Length]
            : new FfiRaycastHit[hits.Length];

        int count;
        fixed (FfiRaycastHit* ptr = ffiHits)
        {
            count = NativeMethods.acacia_physics_raycast_all(
                ffiOrigin,
                ffiDir,
                NormalizeMaxDistance(maxDistance),
                nativeQuery,
                (IntPtr)ptr,
                ffiHits.Length);
        }

        int written = ClampNativeCount(count, hits.Length);
        for (int i = 0; i < written; i++)
            hits[i] = ToPhysicsHit(ffiHits[i]);

        return written;
    }

    public static bool SphereCast(
        Vector3 origin,
        float radius,
        Vector3 direction,
        out PhysicsHit hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default) =>
        Shapecast(origin, radius, default, Quaternion.Identity, direction, out hit, maxDistance, query, ShapeCastKind.Sphere);

    public static unsafe bool CapsuleCast(
        Vector3 pointA,
        Vector3 pointB,
        float radius,
        Vector3 direction,
        out PhysicsHit hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default)
    {
        FfiRaycastHit ffiHit = default;
        byte result = NativeMethods.acacia_physics_capsulecast(
            ToVec3(pointA),
            ToVec3(pointB),
            radius,
            ToVec3(direction),
            NormalizeMaxDistance(maxDistance),
            ToFfiQuery(query),
            (IntPtr)(&ffiHit));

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
        out PhysicsHit hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQuery query = default) =>
        Shapecast(center, 0f, halfExtents, rotation, direction, out hit, maxDistance, query, ShapeCastKind.Box);

    public static bool CheckSphere(Vector3 center, float radius, PhysicsQuery query = default)
    {
        return OverlapSphere(center, radius, query).Length > 0;
    }

    public static bool CheckCapsule(Vector3 pointA, Vector3 pointB, float radius, PhysicsQuery query = default)
    {
        return OverlapCapsule(pointA, pointB, radius, query).Length > 0;
    }

    public static bool CheckBox(
        Vector3 center,
        Vector3 halfExtents,
        Quaternion rotation = default,
        PhysicsQuery query = default)
    {
        return OverlapBox(center, halfExtents, rotation, query).Length > 0;
    }

    public static PhysicsOverlap[] OverlapSphere(Vector3 center, float radius, PhysicsQuery query = default) =>
        OverlapArray(
            capacity => RawOverlapSphere(center, radius, ToFfiQuery(query), capacity));

    public static PhysicsOverlap[] OverlapCapsule(
        Vector3 pointA,
        Vector3 pointB,
        float radius,
        PhysicsQuery query = default) =>
        OverlapArray(
            capacity => RawOverlapCapsule(pointA, pointB, radius, ToFfiQuery(query), capacity));

    public static PhysicsOverlap[] OverlapBox(
        Vector3 center,
        Vector3 halfExtents,
        Quaternion rotation = default,
        PhysicsQuery query = default) =>
        OverlapArray(
            capacity => RawOverlapBox(center, halfExtents, ToQuat(rotation), ToFfiQuery(query), capacity));

    public static int OverlapSphere(
        Vector3 center,
        float radius,
        Span<PhysicsOverlap> results,
        PhysicsQuery query = default) =>
        FillOverlaps(results, RawOverlapSphere(center, radius, ToFfiQuery(query), results.Length));

    public static int OverlapCapsule(
        Vector3 pointA,
        Vector3 pointB,
        float radius,
        Span<PhysicsOverlap> results,
        PhysicsQuery query = default) =>
        FillOverlaps(results, RawOverlapCapsule(pointA, pointB, radius, ToFfiQuery(query), results.Length));

    public static int OverlapBox(
        Vector3 center,
        Vector3 halfExtents,
        Span<PhysicsOverlap> results,
        Quaternion rotation = default,
        PhysicsQuery query = default) =>
        FillOverlaps(results, RawOverlapBox(center, halfExtents, ToQuat(rotation), ToFfiQuery(query), results.Length));

    /// <summary>Enable or disable physics debug visualization.</summary>
    public static bool DebugDraw
    {
        get => _debugDraw;
        set
        {
            NativeMethods.acacia_physics_debug_set_enabled(value ? (byte)1 : (byte)0);
            _debugDraw = value;
        }
    }

    /// <summary>Set which debug visualization categories are drawn.</summary>
    public static PhysicsDebugFlags DebugFlags
    {
        get => _debugFlags;
        set
        {
            NativeMethods.acacia_physics_debug_set_flags((uint)value);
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
        out PhysicsHit hit,
        float maxDistance,
        PhysicsQuery query,
        ShapeCastKind kind)
    {
        var ffiOrigin = ToVec3(origin);
        var ffiDir = ToVec3(direction);
        FfiPhysicsQuery nativeQuery = ToFfiQuery(query);
        FfiRaycastHit ffiHit = default;
        byte result = kind switch
        {
            ShapeCastKind.Sphere => NativeMethods.acacia_physics_spherecast(
                ffiOrigin,
                radius,
                ffiDir,
                NormalizeMaxDistance(maxDistance),
                nativeQuery,
                (IntPtr)(&ffiHit)),
            ShapeCastKind.Box => NativeMethods.acacia_physics_boxcast(
                ffiOrigin,
                ToVec3(size),
                ToQuat(rotation),
                ffiDir,
                NormalizeMaxDistance(maxDistance),
                nativeQuery,
                (IntPtr)(&ffiHit)),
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
        float.IsPositiveInfinity(maxDistance) ? float.MaxValue : maxDistance;

    private static Vec3 ToVec3(Vector3 value) => new()
    {
        X = value.X,
        Y = value.Y,
        Z = value.Z,
    };

    private static Quat ToQuat(Quaternion value)
    {
        if (value == default)
            value = Quaternion.Identity;

        return new Quat
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
            W = value.W,
        };
    }

    private static FfiPhysicsQuery ToFfiQuery(PhysicsQuery query) => new()
    {
        LayerMask = query.LayerMaskValue,
        TriggerMode = (byte)query.Triggers,
        HitBackfaces = query.HitBackfaces ? (byte)1 : (byte)0,
        HasIgnore = query.Ignore != null ? (byte)1 : (byte)0,
        Reserved = 0,
        IgnoreEntity = query.Ignore?.Inner.Bits ?? 0,
    };

    private static PhysicsHit ToPhysicsHit(FfiRaycastHit hit) =>
        new(
            new Vector3(hit.Point.X, hit.Point.Y, hit.Point.Z),
            new Vector3(hit.Normal.X, hit.Normal.Y, hit.Normal.Z),
            hit.Distance,
            new EntityRef(new Entity { Bits = hit.Entity }));

    private static unsafe Entity[] RawOverlapSphere(Vector3 center, float radius, FfiPhysicsQuery query, int capacity)
    {
        if (capacity <= 0)
            return Array.Empty<Entity>();

        var ffiCenter = ToVec3(center);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            int count = NativeMethods.acacia_physics_overlap_sphere(
                ffiCenter,
                radius,
                query,
                (IntPtr)ptr,
                capacity);
            int written = ClampNativeCount(count, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }

        return entities;
    }

    private static unsafe Entity[] RawOverlapCapsule(
        Vector3 pointA,
        Vector3 pointB,
        float radius,
        FfiPhysicsQuery query,
        int capacity)
    {
        if (capacity <= 0)
            return Array.Empty<Entity>();

        var ffiA = ToVec3(pointA);
        var ffiB = ToVec3(pointB);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            int count = NativeMethods.acacia_physics_overlap_capsule(
                ffiA,
                ffiB,
                radius,
                query,
                (IntPtr)ptr,
                capacity);
            int written = ClampNativeCount(count, entities.Length);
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
        int capacity)
    {
        if (capacity <= 0)
            return Array.Empty<Entity>();

        var ffiCenter = ToVec3(center);
        var ffiHalfExtents = ToVec3(halfExtents);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            int count = NativeMethods.acacia_physics_overlap_box(
                ffiCenter,
                ffiHalfExtents,
                rotation,
                query,
                (IntPtr)ptr,
                capacity);
            int written = ClampNativeCount(count, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }

        return entities;
    }

    private static PhysicsOverlap[] OverlapArray(Func<int, Entity[]> rawQuery)
    {
        int capacity = 16;
        Entity[] entities;
        do
        {
            entities = rawQuery(capacity);
            if (entities.Length < capacity)
                break;
            capacity = GrowQueryCapacity(capacity);
        }
        while (capacity > 0);

        if (entities.Length == 0)
            return Array.Empty<PhysicsOverlap>();

        var overlaps = new PhysicsOverlap[entities.Length];
        for (int i = 0; i < entities.Length; i++)
            overlaps[i] = new PhysicsOverlap(new EntityRef(entities[i]));

        return overlaps;
    }

    private static int FillOverlaps(Span<PhysicsOverlap> results, Entity[] entities)
    {
        int written = Math.Min(entities.Length, results.Length);
        for (int i = 0; i < written; i++)
            results[i] = new PhysicsOverlap(new EntityRef(entities[i]));

        return written;
    }

    private static int ClampNativeCount(int count, int capacity) =>
        Math.Clamp(count, 0, capacity);

    private static int GrowQueryCapacity(int capacity)
    {
        if (capacity > int.MaxValue / 2)
            throw new InvalidOperationException("Physics query result capacity exceeded Int32 range.");

        return capacity * 2;
    }
}
