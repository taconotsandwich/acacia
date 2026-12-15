#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Result of a 2D raycast or shapecast.
/// </summary>
public readonly struct PhysicsHit2D
{
    public EntityRef Entity { get; }
    public Node? Node { get; }
    public Vector2 Point { get; }
    public Vector2 Normal { get; }
    public float Distance { get; }

    internal PhysicsHit2D(Vector2 point, Vector2 normal, float distance, EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
        Point = point;
        Normal = normal;
        Distance = distance;
    }
}

/// <summary>Result of a 2D overlap or point-inside query.</summary>
public readonly struct PhysicsOverlap2D
{
    public EntityRef Entity { get; }
    public Node? Node { get; }

    internal PhysicsOverlap2D(EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
    }
}

/// <summary>Controls whether 2D physics queries include trigger colliders.</summary>
public enum QueryTriggerMode2D : byte
{
    /// <summary>Use the global physics setting.</summary>
    UseGlobal = 0,
    /// <summary>Ignore trigger colliders.</summary>
    Ignore = 1,
    /// <summary>Include trigger and non-trigger colliders.</summary>
    Collide = 2,
    /// <summary>Hit only trigger colliders.</summary>
    Only = 3,
}

/// <summary>
/// Filter for 2D physics queries.
/// </summary>
/// <param name="Layers">Layers the query can hit. <c>null</c> means all layers.</param>
/// <param name="TriggerMode">Controls whether trigger colliders are included.</param>
/// <param name="Ignore">A node to exclude from the query.</param>
public readonly record struct PhysicsQueryFilter2D(
    PhysicsLayerMask? Layers = null,
    QueryTriggerMode2D TriggerMode = QueryTriggerMode2D.UseGlobal,
    Node? Ignore = null)
{
    internal uint LayerMaskValue => Layers?.Value ?? uint.MaxValue;
}

/// <summary>
/// Static API for 2D physics queries (raycast / shapecast / overlap / point inside)
/// and gravity. Per-world overloads accept an explicit <c>worldId</c>; the
/// parameterless variants target the default world <c>0</c>.
/// </summary>
public static class Physics2D
{
    private const uint DefaultWorldId = 0;

    /// <summary>Read or write the 2D gravity vector for the default world.</summary>
    public static Vector2 Gravity
    {
        get => GetGravity(DefaultWorldId);
        set => SetGravity(DefaultWorldId, value);
    }

    /// <summary>Read the gravity vector for the given world id.</summary>
    public static unsafe Vector2 GetGravity(uint worldId)
    {
        Vec2 gravity;
        if (NativeMethods.acacia_physics2d_get_gravity(worldId, (nint)(&gravity)) == StatusCode.Ok)
            return new Vector2(gravity.X, gravity.Y);
        return new Vector2(0f, -9.81f);
    }

    /// <summary>Set the gravity vector for the given world id.</summary>
    public static unsafe void SetGravity(uint worldId, Vector2 gravity)
    {
        gravity = PhysicsGuards.RequireFinite(gravity, nameof(gravity));
        var v = new Vec2 { X = gravity.X, Y = gravity.Y };
        NativeMethods.acacia_physics2d_set_gravity(worldId, (nint)(&v));
    }

    // -- Raycast ----------------------------------------------------------

    /// <summary>Cast a 2D ray in the default world.</summary>
    public static bool Raycast(
        Vector2 origin,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default) =>
        Raycast(DefaultWorldId, origin, direction, out hit, maxDistance, query);

    /// <summary>Cast a 2D ray in a specific world.</summary>
    public static unsafe bool Raycast(
        uint worldId,
        Vector2 origin,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default)
    {
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);
        FfiRaycastHit2D ffiHit;
        byte result = NativeMethods.acacia_physics2d_raycast(
            worldId,
            ToVec2(origin),
            ToVec2(direction),
            nativeMaxDistance,
            nativeQuery,
            (nint)(&ffiHit));
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }
        hit = default;
        return false;
    }

    /// <summary>Cast a 2D ray in the default world and return all hits.</summary>
    public static PhysicsHit2D[] RaycastAll(
        Vector2 origin,
        Vector2 direction,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default) =>
        RaycastAll(DefaultWorldId, origin, direction, maxDistance, query);

    /// <summary>Cast a 2D ray in a specific world and return all hits.</summary>
    public static unsafe PhysicsHit2D[] RaycastAll(
        uint worldId,
        Vector2 origin,
        Vector2 direction,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default)
    {
        int capacity = 16;
        FfiRaycastHit2D[] ffiHits;
        int count;
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        var ffiOrigin = ToVec2(origin);
        var ffiDir = ToVec2(direction);
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);

        do
        {
            ffiHits = new FfiRaycastHit2D[capacity];
            fixed (FfiRaycastHit2D* ptr = ffiHits)
            {
                count = NativeMethods.acacia_physics2d_raycast_all(
                    worldId,
                    ffiOrigin,
                    ffiDir,
                    nativeMaxDistance,
                    nativeQuery,
                    (nint)ptr,
                    capacity);
            }
            if (count < capacity)
                break;
            capacity = GrowQueryCapacity(capacity);
        }
        while (capacity > 0);

        int written = ClampNativeCount(count, ffiHits.Length);
        if (written <= 0)
            return Array.Empty<PhysicsHit2D>();

        var hits = new PhysicsHit2D[written];
        for (int i = 0; i < written; i++)
            hits[i] = ToPhysicsHit(ffiHits[i]);
        return hits;
    }

    /// <summary>Cast a 2D ray in the default world and write hits into a caller-provided span.</summary>
    public static int Raycast(
        Vector2 origin,
        Vector2 direction,
        Span<PhysicsHit2D> hits,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default) =>
        Raycast(DefaultWorldId, origin, direction, hits, maxDistance, query);

    /// <summary>Cast a 2D ray in a specific world and write hits into a caller-provided span.</summary>
    public static unsafe int Raycast(
        uint worldId,
        Vector2 origin,
        Vector2 direction,
        Span<PhysicsHit2D> hits,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default)
    {
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);
        if (hits.IsEmpty)
            return 0;

        var ffiOrigin = ToVec2(origin);
        var ffiDir = ToVec2(direction);
        Span<FfiRaycastHit2D> ffiHits = hits.Length <= 64
            ? stackalloc FfiRaycastHit2D[hits.Length]
            : new FfiRaycastHit2D[hits.Length];

        int count;
        fixed (FfiRaycastHit2D* ptr = ffiHits)
        {
            count = NativeMethods.acacia_physics2d_raycast_all(
                worldId,
                    ffiOrigin,
                    ffiDir,
                    nativeMaxDistance,
                    nativeQuery,
                    (nint)ptr,
                ffiHits.Length);
        }

        int written = ClampNativeCount(count, hits.Length);
        for (int i = 0; i < written; i++)
            hits[i] = ToPhysicsHit(ffiHits[i]);

        return written;
    }

    // -- Shapecast --------------------------------------------------------

    /// <summary>Cast a circle along a direction in the default world.</summary>
    public static bool CircleCast(
        Vector2 origin,
        float radius,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default) =>
        CircleCast(DefaultWorldId, origin, 0f, radius, direction, out hit, maxDistance, query);

    /// <summary>Cast a circle along a direction in a specific world.</summary>
    public static unsafe bool CircleCast(
        uint worldId,
        Vector2 origin,
        float angle,
        float radius,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default)
    {
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        angle = PhysicsGuards.RequireFinite(angle, nameof(angle));
        radius = PhysicsGuards.RequirePositive(radius, nameof(radius));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);
        FfiRaycastHit2D ffiHit = default;
        byte result = NativeMethods.acacia_physics2d_circlecast(
            worldId,
            ToVec2(origin),
            angle,
            radius,
            ToVec2(direction),
            nativeMaxDistance,
            nativeQuery,
            (nint)(&ffiHit));
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }
        hit = default;
        return false;
    }

    /// <summary>Cast a (rotated) box along a direction in the default world.</summary>
    public static bool BoxCast(
        Vector2 center,
        Vector2 halfExtents,
        float angle,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default) =>
        BoxCast(DefaultWorldId, center, angle, halfExtents, direction, out hit, maxDistance, query);

    /// <summary>Cast a (rotated) box along a direction in a specific world.</summary>
    public static unsafe bool BoxCast(
        uint worldId,
        Vector2 center,
        float angle,
        Vector2 halfExtents,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default)
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        angle = PhysicsGuards.RequireFinite(angle, nameof(angle));
        halfExtents = PhysicsGuards.RequirePositive(halfExtents, nameof(halfExtents));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);
        FfiRaycastHit2D ffiHit = default;
        byte result = NativeMethods.acacia_physics2d_boxcast(
            worldId,
            ToVec2(center),
            angle,
            ToVec2(halfExtents),
            ToVec2(direction),
            nativeMaxDistance,
            nativeQuery,
            (nint)(&ffiHit));
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }
        hit = default;
        return false;
    }

    /// <summary>Cast a 2D query shape along a direction in the default world.</summary>
    public static bool ShapeCast(
        QueryShape2D shape,
        Vector2 origin,
        float angle,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default) =>
        ShapeCast(DefaultWorldId, shape, origin, angle, direction, out hit, maxDistance, query);

    /// <summary>Cast a 2D query shape along a direction in a specific world.</summary>
    public static unsafe bool ShapeCast(
        uint worldId,
        QueryShape2D shape,
        Vector2 origin,
        float angle,
        Vector2 direction,
        out PhysicsHit2D hit,
        float maxDistance = float.PositiveInfinity,
        PhysicsQueryFilter2D query = default)
    {
        FfiQueryShape2D ffiShape = shape.ToFfi(nameof(shape));
        origin = PhysicsGuards.RequireFinite(origin, nameof(origin));
        angle = PhysicsGuards.RequireFinite(angle, nameof(angle));
        direction = PhysicsGuards.RequireNonZero(direction, nameof(direction));
        float nativeMaxDistance = NormalizeMaxDistance(maxDistance);
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);
        FfiRaycastHit2D ffiHit = default;
        byte result = NativeMethods.acacia_physics2d_shapecast(
            worldId,
            ffiShape,
            ToVec2(origin),
            angle,
            ToVec2(direction),
            nativeMaxDistance,
            nativeQuery,
            (nint)(&ffiHit));
        if (result != 0)
        {
            hit = ToPhysicsHit(ffiHit);
            return true;
        }
        hit = default;
        return false;
    }

    /// <summary>
    /// Compute the minimal translation pushing a 2D query shape out of overlapping colliders in the default world.
    /// </summary>
    public static Vector2 Depenetration(
        QueryShape2D shape,
        Vector2 origin,
        float angle = 0f,
        float skinWidth = 0f,
        PhysicsQueryFilter2D query = default) =>
        Depenetration(DefaultWorldId, shape, origin, angle, skinWidth, query);

    /// <summary>
    /// Compute the minimal translation pushing a 2D query shape out of overlapping colliders in a specific world.
    /// </summary>
    public static unsafe Vector2 Depenetration(
        uint worldId,
        QueryShape2D shape,
        Vector2 origin,
        float angle = 0f,
        float skinWidth = 0f,
        PhysicsQueryFilter2D query = default)
    {
        FfiQueryShape2D ffiShape = shape.ToFfi(nameof(shape));
        Vec2 ffiOrigin = ToVec2(origin);
        angle = PhysicsGuards.RequireFinite(angle, nameof(angle));
        float nativeSkinWidth = PhysicsGuards.RequireNonNegative(skinWidth, nameof(skinWidth));
        FfiPhysicsQuery2D nativeQuery = ToFfiQuery(query);
        Vec2 push;
        StatusCode status = NativeMethods.acacia_physics2d_depenetration(
            worldId,
            ffiShape,
            ffiOrigin,
            angle,
            nativeSkinWidth,
            nativeQuery,
            (nint)(&push));
        PhysicsGuards.ThrowIfFailed(status, nameof(Depenetration));
        return new Vector2(push.X, push.Y);
    }

    // -- Overlap ----------------------------------------------------------

    /// <summary>Find all entities whose colliders overlap a circle (default world).</summary>
    public static PhysicsOverlap2D[] OverlapCircle(
        Vector2 center,
        float radius,
        PhysicsQueryFilter2D query = default) =>
        OverlapCircle(DefaultWorldId, center, radius, query);

    /// <summary>Find all entities whose colliders overlap a circle in a specific world.</summary>
    public static PhysicsOverlap2D[] OverlapCircle(
        uint worldId,
        Vector2 center,
        float radius,
        PhysicsQueryFilter2D query = default) =>
        OverlapArray(capacity => RawOverlapCircle(worldId, center, radius, ToFfiQuery(query), capacity));

    /// <summary>Find all entities whose colliders overlap a (rotated) box (default world).</summary>
    public static PhysicsOverlap2D[] OverlapBox(
        Vector2 center,
        Vector2 halfExtents,
        float angle = 0f,
        PhysicsQueryFilter2D query = default) =>
        OverlapBox(DefaultWorldId, center, halfExtents, angle, query);

    /// <summary>Find all entities whose colliders overlap a (rotated) box in a specific world.</summary>
    public static PhysicsOverlap2D[] OverlapBox(
        uint worldId,
        Vector2 center,
        Vector2 halfExtents,
        float angle = 0f,
        PhysicsQueryFilter2D query = default) =>
        OverlapArray(capacity => RawOverlapBox(worldId, center, halfExtents, angle, ToFfiQuery(query), capacity));

    /// <summary>Find all entities whose colliders contain the given 2D point (default world).</summary>
    public static PhysicsOverlap2D[] PointInside(Vector2 point, PhysicsQueryFilter2D query = default) =>
        PointInside(DefaultWorldId, point, query);

    /// <summary>Find all entities whose colliders contain the given 2D point in a specific world.</summary>
    public static PhysicsOverlap2D[] PointInside(uint worldId, Vector2 point, PhysicsQueryFilter2D query = default) =>
        OverlapArray(capacity => RawPointInside(worldId, point, ToFfiQuery(query), capacity));

    /// <summary>Return true when any collider overlaps a circle in the default world.</summary>
    public static bool CheckCircle(Vector2 center, float radius, PhysicsQueryFilter2D query = default) =>
        CheckCircle(DefaultWorldId, center, radius, query);

    /// <summary>Return true when any collider overlaps a circle in a specific world.</summary>
    public static bool CheckCircle(uint worldId, Vector2 center, float radius, PhysicsQueryFilter2D query = default) =>
        RawOverlapCircle(worldId, center, radius, ToFfiQuery(query), capacity: 1).Length > 0;

    /// <summary>Return true when any collider overlaps a rotated box in the default world.</summary>
    public static bool CheckBox(
        Vector2 center,
        Vector2 halfExtents,
        float angle = 0f,
        PhysicsQueryFilter2D query = default) =>
        CheckBox(DefaultWorldId, center, halfExtents, angle, query);

    /// <summary>Return true when any collider overlaps a rotated box in a specific world.</summary>
    public static bool CheckBox(
        uint worldId,
        Vector2 center,
        Vector2 halfExtents,
        float angle = 0f,
        PhysicsQueryFilter2D query = default) =>
        RawOverlapBox(worldId, center, halfExtents, angle, ToFfiQuery(query), capacity: 1).Length > 0;

    /// <summary>Return true when any collider contains the point in the default world.</summary>
    public static bool CheckPoint(Vector2 point, PhysicsQueryFilter2D query = default) =>
        CheckPoint(DefaultWorldId, point, query);

    /// <summary>Return true when any collider contains the point in a specific world.</summary>
    public static bool CheckPoint(uint worldId, Vector2 point, PhysicsQueryFilter2D query = default) =>
        RawPointInside(worldId, point, ToFfiQuery(query), capacity: 1).Length > 0;

    /// <summary>Find circle overlaps in the default world and write them into a caller-provided span.</summary>
    public static int OverlapCircle(
        Vector2 center,
        float radius,
        Span<PhysicsOverlap2D> results,
        PhysicsQueryFilter2D query = default) =>
        OverlapCircle(DefaultWorldId, center, radius, results, query);

    /// <summary>Find circle overlaps in a specific world and write them into a caller-provided span.</summary>
    public static int OverlapCircle(
        uint worldId,
        Vector2 center,
        float radius,
        Span<PhysicsOverlap2D> results,
        PhysicsQueryFilter2D query = default) =>
        FillOverlaps(results, RawOverlapCircle(worldId, center, radius, ToFfiQuery(query), results.Length));

    /// <summary>Find box overlaps in the default world and write them into a caller-provided span.</summary>
    public static int OverlapBox(
        Vector2 center,
        Vector2 halfExtents,
        Span<PhysicsOverlap2D> results,
        float angle = 0f,
        PhysicsQueryFilter2D query = default) =>
        OverlapBox(DefaultWorldId, center, halfExtents, results, angle, query);

    /// <summary>Find box overlaps in a specific world and write them into a caller-provided span.</summary>
    public static int OverlapBox(
        uint worldId,
        Vector2 center,
        Vector2 halfExtents,
        Span<PhysicsOverlap2D> results,
        float angle = 0f,
        PhysicsQueryFilter2D query = default) =>
        FillOverlaps(results, RawOverlapBox(worldId, center, halfExtents, angle, ToFfiQuery(query), results.Length));

    /// <summary>Find point-containing colliders in the default world and write them into a caller-provided span.</summary>
    public static int PointInside(
        Vector2 point,
        Span<PhysicsOverlap2D> results,
        PhysicsQueryFilter2D query = default) =>
        PointInside(DefaultWorldId, point, results, query);

    /// <summary>Find point-containing colliders in a specific world and write them into a caller-provided span.</summary>
    public static int PointInside(
        uint worldId,
        Vector2 point,
        Span<PhysicsOverlap2D> results,
        PhysicsQueryFilter2D query = default) =>
        FillOverlaps(results, RawPointInside(worldId, point, ToFfiQuery(query), results.Length));

    // -- Helpers ----------------------------------------------------------

    private static unsafe Entity[] RawOverlapCircle(
        uint worldId,
        Vector2 center,
        float radius,
        FfiPhysicsQuery2D query,
        int capacity)
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        radius = PhysicsGuards.RequirePositive(radius, nameof(radius));
        if (capacity <= 0)
            return Array.Empty<Entity>();

        var ffiCenter = ToVec2(center);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            int count = NativeMethods.acacia_physics2d_overlap_circle(
                worldId,
                ffiCenter,
                radius,
                query,
                (nint)ptr,
                capacity);
            int written = ClampNativeCount(count, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }
        return entities;
    }

    private static unsafe Entity[] RawOverlapBox(
        uint worldId,
        Vector2 center,
        Vector2 halfExtents,
        float angle,
        FfiPhysicsQuery2D query,
        int capacity)
    {
        center = PhysicsGuards.RequireFinite(center, nameof(center));
        halfExtents = PhysicsGuards.RequirePositive(halfExtents, nameof(halfExtents));
        angle = PhysicsGuards.RequireFinite(angle, nameof(angle));
        if (capacity <= 0)
            return Array.Empty<Entity>();

        var ffiCenter = ToVec2(center);
        var ffiHalf = ToVec2(halfExtents);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            int count = NativeMethods.acacia_physics2d_overlap_box(
                worldId,
                ffiCenter,
                angle,
                ffiHalf,
                query,
                (nint)ptr,
                capacity);
            int written = ClampNativeCount(count, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }
        return entities;
    }

    private static unsafe Entity[] RawPointInside(
        uint worldId,
        Vector2 point,
        FfiPhysicsQuery2D query,
        int capacity)
    {
        point = PhysicsGuards.RequireFinite(point, nameof(point));
        if (capacity <= 0)
            return Array.Empty<Entity>();

        var ffiPoint = ToVec2(point);
        var entities = new Entity[capacity];
        fixed (Entity* ptr = entities)
        {
            int count = NativeMethods.acacia_physics2d_point_inside(
                worldId,
                ffiPoint,
                query,
                (nint)ptr,
                capacity);
            int written = ClampNativeCount(count, entities.Length);
            if (written < entities.Length)
                Array.Resize(ref entities, written);
        }
        return entities;
    }

    private static PhysicsOverlap2D[] OverlapArray(Func<int, Entity[]> rawQuery)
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
            return Array.Empty<PhysicsOverlap2D>();

        var overlaps = new PhysicsOverlap2D[entities.Length];
        for (int i = 0; i < entities.Length; i++)
            overlaps[i] = new PhysicsOverlap2D(new EntityRef(entities[i]));
        return overlaps;
    }

    private static int FillOverlaps(Span<PhysicsOverlap2D> results, Entity[] entities)
    {
        int written = Math.Min(entities.Length, results.Length);
        for (int i = 0; i < written; i++)
            results[i] = new PhysicsOverlap2D(new EntityRef(entities[i]));
        return written;
    }

    private static FfiPhysicsQuery2D ToFfiQuery(PhysicsQueryFilter2D query)
    {
        QueryTriggerMode2D triggerMode = PhysicsGuards.RequireQueryTriggerMode2D(query.TriggerMode, nameof(query.TriggerMode));
        return new FfiPhysicsQuery2D
        {
            LayerMask = query.LayerMaskValue,
            TriggerMode = (byte)triggerMode,
            HasIgnore = query.Ignore != null ? (byte)1 : (byte)0,
            Reserved0 = 0,
            Reserved1 = 0,
            IgnoreEntity = query.Ignore?.Inner.Bits ?? 0,
        };
    }

    private static Vec2 ToVec2(Vector2 value)
    {
        value = PhysicsGuards.RequireFinite(value, nameof(value));
        return new Vec2 { X = value.X, Y = value.Y };
    }

    private static PhysicsHit2D ToPhysicsHit(FfiRaycastHit2D hit) =>
        new(
            new Vector2(hit.Point.X, hit.Point.Y),
            new Vector2(hit.Normal.X, hit.Normal.Y),
            hit.Distance,
            new EntityRef(new Entity { Bits = hit.Entity }));

    private static float NormalizeMaxDistance(float maxDistance) =>
        PhysicsGuards.NormalizeMaxDistance(maxDistance, nameof(maxDistance));

    private static int ClampNativeCount(int count, int capacity) =>
        Math.Clamp(count, 0, capacity);

    private static int GrowQueryCapacity(int capacity)
    {
        if (capacity > int.MaxValue / 2)
            throw new InvalidOperationException("Physics2D query result capacity exceeded Int32 range.");
        return capacity * 2;
    }
}
