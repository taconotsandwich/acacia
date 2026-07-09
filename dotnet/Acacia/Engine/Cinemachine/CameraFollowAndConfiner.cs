using System.Numerics;

namespace Acacia.Engine.Cinemachine;

public sealed partial class CameraFollow2D : AcaciaScript2D, ILateUpdate
{
    public Transform2D? Target;
    public Vector2 Offset;
    public float Damping = 12.0f;

    public void LateUpdate()
    {
        if (Target is not { IsAlive: true } target)
            return;

        var desired = target.WorldPosition + Offset;
        Transform2D.WorldPosition = DampedMove(Transform2D.WorldPosition, desired, Time.DeltaTime, Damping);
    }

    internal static Vector2 DampedMove(Vector2 current, Vector2 target, float deltaTime, float damping)
    {
        RuntimeReferenceGuards.RequireFinite(current, nameof(current));
        RuntimeReferenceGuards.RequireFinite(target, nameof(target));
        RuntimeReferenceGuards.RequireFinite(deltaTime, nameof(deltaTime));
        RuntimeReferenceGuards.RequireFinite(damping, nameof(damping));
        if (deltaTime < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(deltaTime), deltaTime, "Delta time must be non-negative.");
        if (damping < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(damping), damping, "Damping must be non-negative.");

        if (damping == 0.0f)
            return target;

        var alpha = 1.0f - MathF.Exp(-damping * deltaTime);
        return Vector2.Lerp(current, target, alpha);
    }
}

public sealed partial class CameraFollow3D : AcaciaScript3D, ILateUpdate
{
    public Transform3D? Target;
    public Vector3 Offset = new(0.0f, 4.0f, -8.0f);
    public float Damping = 12.0f;

    public void LateUpdate()
    {
        if (Target is not { IsAlive: true } target)
            return;

        var desired = target.WorldPosition + Offset;
        Transform3D.WorldPosition = DampedMove(Transform3D.WorldPosition, desired, Time.DeltaTime, Damping);
    }

    internal static Vector3 DampedMove(Vector3 current, Vector3 target, float deltaTime, float damping)
    {
        RuntimeReferenceGuards.RequireFinite(current, nameof(current));
        RuntimeReferenceGuards.RequireFinite(target, nameof(target));
        RuntimeReferenceGuards.RequireFinite(deltaTime, nameof(deltaTime));
        RuntimeReferenceGuards.RequireFinite(damping, nameof(damping));
        if (deltaTime < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(deltaTime), deltaTime, "Delta time must be non-negative.");
        if (damping < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(damping), damping, "Damping must be non-negative.");

        if (damping == 0.0f)
            return target;

        var alpha = 1.0f - MathF.Exp(-damping * deltaTime);
        return Vector3.Lerp(current, target, alpha);
    }
}

public sealed partial class CameraConfiner2D : AcaciaScript2D, ILateUpdate
{
    public Vector2 BoundsCenter;
    public Vector2 BoundsSize = new(100.0f, 100.0f);

    public void LateUpdate()
    {
        Transform2D.WorldPosition = Clamp(
            Transform2D.WorldPosition,
            new ConfinerBounds2D(BoundsCenter, BoundsSize));
    }

    internal static Vector2 Clamp(Vector2 position, ConfinerBounds2D bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        var min = bounds.Min;
        var max = bounds.Max;
        return new Vector2(
            Math.Clamp(position.X, min.X, max.X),
            Math.Clamp(position.Y, min.Y, max.Y));
    }

    internal readonly record struct ConfinerBounds2D
    {
        public ConfinerBounds2D(Vector2 center, Vector2 size)
        {
            RuntimeReferenceGuards.RequireFinite(center, nameof(center));
            RuntimeReferenceGuards.RequireFinite(size, nameof(size));
            if (size.X < 0.0f || size.Y < 0.0f)
                throw new ArgumentOutOfRangeException(nameof(size), size, "Bounds size components must be non-negative.");
            Center = center;
            Extents = size * 0.5f;
        }

        public Vector2 Center { get; }

        public Vector2 Extents { get; }

        public Vector2 Min => Center - Extents;

        public Vector2 Max => Center + Extents;
    }
}

public sealed partial class CameraConfiner3D : AcaciaScript3D, ILateUpdate
{
    public Vector3 BoundsCenter;
    public Vector3 BoundsSize = new(100.0f, 100.0f, 100.0f);

    public void LateUpdate()
    {
        Transform3D.WorldPosition = Clamp(
            Transform3D.WorldPosition,
            new Bounds(BoundsCenter, BoundsSize));
    }

    internal static Vector3 Clamp(Vector3 position, Bounds bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        RuntimeReferenceGuards.RequireFinite(bounds.Center, $"{nameof(bounds)}.{nameof(bounds.Center)}");
        RuntimeReferenceGuards.RequireFinite(bounds.Extents, $"{nameof(bounds)}.{nameof(bounds.Extents)}");
        if (bounds.Extents.X < 0.0f || bounds.Extents.Y < 0.0f || bounds.Extents.Z < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(bounds), bounds, "Bounds extents must be non-negative.");

        var min = bounds.Min;
        var max = bounds.Max;
        return new Vector3(
            Math.Clamp(position.X, min.X, max.X),
            Math.Clamp(position.Y, min.Y, max.Y),
            Math.Clamp(position.Z, min.Z, max.Z));
    }
}
