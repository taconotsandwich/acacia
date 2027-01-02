using System.Buffers;
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Provides explicit local-space and world-space 2D transform access for a node.
/// All access goes through FFI; read-your-writes during deferred script dispatch
/// is provided by the native read-through overlay.
/// </summary>
public sealed partial class Transform2D : Component2D
{
    internal Transform2D(Entity entity)
    {
        Entity = entity;
        Transform2D = this;
    }

    internal static Transform2D For(Entity entity)
    {
        return (Transform2D)(
            NativeComponentCache.GetOrCreate(entity, ManagedComponentKind.Transform2D, () => new Transform2D(entity))
            ?? throw new InvalidOperationException("Cannot create a Transform2D wrapper for a null entity.")
        );
    }

    /// <summary>Get or set this node's local-space 2D position.</summary>
    public Vector2 LocalPosition
    {
        get
        {
            var (position, _, _) = GetLocalTransform();
            return position;
        }
        set
        {
            var (_, rotation, scale) = GetLocalTransform();
            SetLocalTransform(value, rotation, scale);
        }
    }

    /// <summary>Get or set this node's world-space 2D position.</summary>
    public Vector2 WorldPosition
    {
        get
        {
            var (position, _, _) = GetWorldTransform();
            return position;
        }
        set
        {
            EnsureAlive();
            if (TryGetParentWorldTransform(out var parentPosition, out var parentRotation, out var parentScale))
            {
                var unrotated = Rotate(value - parentPosition, -parentRotation);
                LocalPosition = Divide(unrotated, parentScale);
                return;
            }
            LocalPosition = value;
        }
    }

    /// <summary>Get or set this node's local-space rotation in radians.</summary>
    public float LocalRotation
    {
        get
        {
            var (_, rotation, _) = GetLocalTransform();
            return rotation;
        }
        set
        {
            var (position, _, scale) = GetLocalTransform();
            SetLocalTransform(position, value, scale);
        }
    }

    /// <summary>Get or set this node's world-space rotation in radians.</summary>
    public float WorldRotation
    {
        get
        {
            var (_, rotation, _) = GetWorldTransform();
            return rotation;
        }
        set
        {
            EnsureAlive();
            if (TryGetParentWorldTransform(out _, out var parentRotation, out _))
            {
                LocalRotation = value - parentRotation;
                return;
            }
            LocalRotation = value;
        }
    }

    /// <summary>Get or set this node's local-space scale.</summary>
    public Vector2 LocalScale
    {
        get
        {
            var (_, _, scale) = GetLocalTransform();
            return scale;
        }
        set
        {
            var (position, rotation, _) = GetLocalTransform();
            SetLocalTransform(position, rotation, value);
        }
    }

    /// <summary>Get or set this node's world-space scale.</summary>
    public Vector2 WorldScale
    {
        get
        {
            var (_, _, scale) = GetWorldTransform();
            return scale;
        }
        set
        {
            EnsureAlive();
            if (TryGetParentWorldTransform(out _, out _, out var parentScale))
            {
                LocalScale = Divide(value, parentScale);
                return;
            }
            LocalScale = value;
        }
    }

    /// <summary>Get this node's full local-space 2D transform.</summary>
    public (Vector2 Position, float Rotation, Vector2 Scale) GetLocalTransform()
    {
        EnsureAlive();
        if (TransformFrameCache.TryReadLocal2D(Entity, out var cached))
            return FromFfiTransform(cached);

        unsafe
        {
            FfiTransform2D t;
            var status = NativeMethods.acacia_transform2d_get(Entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read local transform");
            TransformFrameCache.StoreLocal2D(Entity, t);
            return FromFfiTransform(t);
        }
    }

    /// <summary>Set this node's full local-space 2D transform.</summary>
    public void SetLocalTransform(Vector2 position, float rotation, Vector2 scale)
    {
        EnsureAlive();
        unsafe
        {
            var t = ToFfiTransform(position, rotation, scale);
            if (TransformFrameCache.TryQueueLocal2D(Entity, t))
                return;

            var status = NativeMethods.acacia_transform2d_set(Entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to write local transform");
        }
    }

    /// <summary>
    /// Set the full local-space 2D pose without its jump contributing object motion
    /// or physics interpolation, resetting the physics body pose to match.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The render motion snapshot is already in use. No teleport pose is applied;
    /// retry before the next render preparation.
    /// </exception>
    public void Teleport(Vector2 position, float rotation, Vector2 scale)
    {
        EnsureAlive();
        TransformFrameCache.CommitPendingWrites();
        unsafe
        {
            var transform = ToFfiTransform(position, rotation, scale);
            var status = NativeMethods.acacia_transform2d_teleport(Entity, (IntPtr)(&transform));
            TeleportException.ThrowIfRefused(status, "Failed to teleport local transform");
            ThrowIfFailed(status, "Failed to teleport local transform");
            TransformFrameCache.RecordTeleport2D(Entity, transform);
        }
    }

    /// <summary>Read local-space positions for a batch of 2D transforms.</summary>
    internal static void GetLocalPositions(ReadOnlySpan<Transform2D> transforms, Span<Vector2> positions)
    {
        var count = transforms.Length;
        if (positions.Length < count)
            throw new ArgumentException(
                "Destination position span is shorter than the transform batch.",
                nameof(positions)
            );
        if (count == 0)
            return;

        TransformFrameCache.CommitPendingWrites();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiPositions = ArrayPool<Vec2>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Vec2* positionPtr = ffiPositions)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_get_position_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read local position batch");
                }
            }

            for (var i = 0; i < count; i++)
                positions[i] = FromFfiVec2(ffiPositions[i]);
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Vec2>.Shared.Return(ffiPositions);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set local-space positions for a batch of 2D transforms.</summary>
    internal static void SetLocalPositions(ReadOnlySpan<Transform2D> transforms, ReadOnlySpan<Vector2> positions)
    {
        if (transforms.Length != positions.Length)
            throw new ArgumentException("Transform and position batches must have the same length.", nameof(positions));

        var count = transforms.Length;
        if (count == 0)
            return;

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiPositions = ArrayPool<Vec2>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));
            for (var i = 0; i < count; i++)
                ffiPositions[i] = ToFfiVec2(positions[i]);

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Vec2* positionPtr = ffiPositions)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_set_position_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to write local position batch");
                }
            }
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Vec2>.Shared.Return(ffiPositions);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Read local-space rotations for a batch of 2D transforms.</summary>
    internal static void GetLocalRotations(ReadOnlySpan<Transform2D> transforms, Span<float> rotations)
    {
        var count = transforms.Length;
        if (rotations.Length < count)
            throw new ArgumentException(
                "Destination rotation span is shorter than the transform batch.",
                nameof(rotations)
            );
        if (count == 0)
            return;

        TransformFrameCache.CommitPendingWrites();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (float* rotationPtr = rotations)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_get_rotation_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read local rotation batch");
                }
            }
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set local-space rotations for a batch of 2D transforms.</summary>
    internal static void SetLocalRotations(ReadOnlySpan<Transform2D> transforms, ReadOnlySpan<float> rotations)
    {
        if (transforms.Length != rotations.Length)
            throw new ArgumentException("Transform and rotation batches must have the same length.", nameof(rotations));

        var count = transforms.Length;
        if (count == 0)
            return;

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiRotations = ArrayPool<float>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));
            rotations.CopyTo(ffiRotations.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (float* rotationPtr = ffiRotations)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_set_rotation_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to write local rotation batch");
                }
            }
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<float>.Shared.Return(ffiRotations);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Read world-space positions for a batch of 2D transforms.</summary>
    internal static void GetWorldPositions(ReadOnlySpan<Transform2D> transforms, Span<Vector2> positions)
    {
        var count = transforms.Length;
        if (positions.Length < count)
            throw new ArgumentException(
                "Destination position span is shorter than the transform batch.",
                nameof(positions)
            );
        if (count == 0)
            return;

        TransformFrameCache.CommitPendingWrites();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiPositions = ArrayPool<Vec2>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Vec2* positionPtr = ffiPositions)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_get_world_position_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read world position batch");
                }
            }

            for (var i = 0; i < count; i++)
                positions[i] = FromFfiVec2(ffiPositions[i]);
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Vec2>.Shared.Return(ffiPositions);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Read world-space rotations for a batch of 2D transforms.</summary>
    internal static void GetWorldRotations(ReadOnlySpan<Transform2D> transforms, Span<float> rotations)
    {
        var count = transforms.Length;
        if (rotations.Length < count)
            throw new ArgumentException(
                "Destination rotation span is shorter than the transform batch.",
                nameof(rotations)
            );
        if (count == 0)
            return;

        TransformFrameCache.CommitPendingWrites();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (float* rotationPtr = rotations)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_get_world_rotation_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read world rotation batch");
                }
            }
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set full local-space transforms for a batch of 2D transforms.</summary>
    internal static void SetLocalTransforms(
        ReadOnlySpan<Transform2D> transforms,
        ReadOnlySpan<(Vector2 Position, float Rotation, Vector2 Scale)> poses
    )
    {
        if (transforms.Length != poses.Length)
            throw new ArgumentException("Transform and pose batches must have the same length.", nameof(poses));

        var count = transforms.Length;
        if (count == 0)
            return;

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiTransforms = ArrayPool<FfiTransform2D>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            for (var i = 0; i < count; i++)
            {
                var transform = transforms[i];
                if (transform is null)
                    throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
                entities[i] = transform.Entity;
                ffiTransforms[i] = ToFfiTransform(poses[i].Position, poses[i].Rotation, poses[i].Scale);
            }

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (FfiTransform2D* transformPtr = ffiTransforms)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_set_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)transformPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to write local transform batch");
                }
            }
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<FfiTransform2D>.Shared.Return(ffiTransforms);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set this node's full world-space 2D transform.</summary>
    /// <summary>Gets or sets the node's local transform as a <see cref="NodePose2D"/>.</summary>
    public NodePose2D LocalPose
    {
        get
        {
            var (position, rotation, scale) = GetLocalTransform();
            return new NodePose2D(position, rotation, scale);
        }
        set
        {
            RuntimeReferenceGuards.RequireNodePose(value, nameof(value));
            SetLocalTransform(value.Position, value.Rotation, value.Scale);
        }
    }

    /// <summary>Gets or sets the node's world-space transform as a <see cref="NodePose2D"/>.</summary>
    public NodePose2D WorldPose
    {
        get
        {
            var (position, rotation, scale) = GetWorldTransform();
            return new NodePose2D(position, rotation, scale);
        }
        set => SetWorldPose(value);
    }

    /// <summary>Set position, rotation and scale in world space via a <see cref="NodePose2D"/>.</summary>
    public void SetWorldPose(NodePose2D pose)
    {
        RuntimeReferenceGuards.RequireNodePose(pose, nameof(pose));
        SetWorldTransform(pose.Position, pose.Rotation, pose.Scale);
    }

    public void SetWorldTransform(Vector2 position, float rotation, Vector2 scale)
    {
        EnsureAlive();
        if (TryGetParentWorldTransform(out var parentPosition, out var parentRotation, out var parentScale))
        {
            var localPosition = Divide(Rotate(position - parentPosition, -parentRotation), parentScale);
            var localRotation = rotation - parentRotation;
            var localScale = Divide(scale, parentScale);
            SetLocalTransform(localPosition, localRotation, localScale);
            return;
        }

        SetLocalTransform(position, rotation, scale);
    }

    /// <summary>Read full world-space transforms for a batch of 2D transforms.</summary>
    internal static void GetWorldTransforms(
        ReadOnlySpan<Transform2D> transforms,
        Span<(Vector2 Position, float Rotation, Vector2 Scale)> poses
    )
    {
        var count = transforms.Length;
        if (poses.Length < count)
            throw new ArgumentException("Destination pose span is shorter than the transform batch.", nameof(poses));
        if (count == 0)
            return;

        TransformFrameCache.CommitPendingWrites();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiTransforms = ArrayPool<FfiTransform2D>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            for (var i = 0; i < count; i++)
            {
                var transform = transforms[i];
                if (transform is null)
                    throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
                entities[i] = transform.Entity;
            }

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (FfiTransform2D* transformPtr = ffiTransforms)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform2d_get_world_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)transformPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read world transform batch");
                }
            }

            for (var i = 0; i < count; i++)
                poses[i] = FromFfiTransform(ffiTransforms[i]);
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<FfiTransform2D>.Shared.Return(ffiTransforms);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>The world-space right direction for this node's local +X axis (direction of rotation 0).</summary>
    public Vector2 Right
    {
        get
        {
            float rotation = WorldRotation;
            return new Vector2(MathF.Cos(rotation), MathF.Sin(rotation));
        }
    }

    /// <summary>The world-space up direction for this node's local +Y axis.</summary>
    public Vector2 Up
    {
        get
        {
            float rotation = WorldRotation;
            return new Vector2(-MathF.Sin(rotation), MathF.Cos(rotation));
        }
    }

    /// <summary>
    /// Rotate so that the local +X axis (the direction of rotation 0) points toward
    /// <paramref name="worldTarget"/> in world space. A target closer than <c>1e-4</c>
    /// leaves the rotation unchanged.
    /// </summary>
    public void LookAt(Vector2 worldTarget)
    {
        var direction = worldTarget - WorldPosition;
        if (direction.LengthSquared() < 1e-8f)
            return;
        WorldRotation = MathF.Atan2(direction.Y, direction.X);
    }

    /// <summary>Move this node by a local-space offset.</summary>
    public void MoveLocal(Vector2 localOffset) => LocalPosition += localOffset;

    /// <summary>Move this node by a world-space offset.</summary>
    public void MoveWorld(Vector2 worldOffset) => WorldPosition += worldOffset;

    /// <summary>Apply an additional local-space rotation in radians.</summary>
    public void RotateLocal(float radians) => LocalRotation += radians;

    /// <summary>Apply an additional world-space rotation in radians.</summary>
    public void RotateWorld(float radians) => WorldRotation += radians;

    /// <summary>Transform a point from local space to world space.</summary>
    public Vector2 TransformPoint(Vector2 localPoint)
    {
        var (position, rotation, scale) = GetWorldTransform();
        var scaled = new Vector2(localPoint.X * scale.X, localPoint.Y * scale.Y);
        return Rotate(scaled, rotation) + position;
    }

    /// <summary>Transform a point from world space to local space.</summary>
    public Vector2 InverseTransformPoint(Vector2 worldPoint)
    {
        var (position, rotation, scale) = GetWorldTransform();
        return Divide(Rotate(worldPoint - position, -rotation), scale);
    }

    /// <summary>Rotate a direction from local space to world space, ignoring position and scale.</summary>
    public Vector2 TransformDirection(Vector2 localDirection) => Rotate(localDirection, WorldRotation);

    /// <summary>Rotate a direction from world space to local space, ignoring position and scale.</summary>
    public Vector2 InverseTransformDirection(Vector2 worldDirection) => Rotate(worldDirection, -WorldRotation);

    /// <summary>Get this node's full world-space 2D transform.</summary>
    public (Vector2 Position, float Rotation, Vector2 Scale) GetWorldTransform()
    {
        EnsureAlive();
        if (TransformFrameCache.TryReadWorld2D(Entity, out var cached))
            return FromFfiTransform(cached);

        unsafe
        {
            FfiTransform2D t;
            var status = NativeMethods.acacia_transform2d_get_world(Entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read world transform");
            TransformFrameCache.StoreWorld2D(Entity, t);
            return FromFfiTransform(t);
        }
    }

    private bool TryGetParentWorldTransform(out Vector2 position, out float rotation, out Vector2 scale)
    {
        var parent = NativeMethods.acacia_entity_get_parent(Entity);
        // A general parent has no world pose: this node is a transform root.
        if (parent.Bits == 0 || Node.IsGeneralNode(parent))
        {
            position = default;
            rotation = 0f;
            scale = Vector2.One;
            return false;
        }

        unsafe
        {
            FfiTransform2D t;
            if (TransformFrameCache.TryReadWorld2D(parent, out t))
            {
                (position, rotation, scale) = FromFfiTransform(t);
                return true;
            }

            var status = NativeMethods.acacia_transform2d_get_world(parent, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read parent world transform");
            TransformFrameCache.StoreWorld2D(parent, t);
            (position, rotation, scale) = FromFfiTransform(t);
            return true;
        }
    }

    private void EnsureAlive() => EntityGuards.EnsureAlive(Entity);

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void ThrowIfBatchFailed(StatusCode status, ReadOnlySpan<StatusCode> statuses, string message)
    {
        if (status == StatusCode.Ok)
            return;

        for (var i = 0; i < statuses.Length; i++)
        {
            if (statuses[i] != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe($"{message} at index {i}", statuses[i]));
        }

        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void FillEntityBatch(ReadOnlySpan<Transform2D> transforms, Span<Entity> entities)
    {
        for (var i = 0; i < transforms.Length; i++)
        {
            var transform = transforms[i];
            if (transform is null)
                throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
            entities[i] = transform.Entity;
        }
    }

    private static (Vector2 Position, float Rotation, Vector2 Scale) FromFfiTransform(FfiTransform2D t)
    {
        return (new Vector2(t.Position.X, t.Position.Y), t.Rotation, new Vector2(t.Scale.X, t.Scale.Y));
    }

    private static Vector2 FromFfiVec2(Vec2 value) => new(value.X, value.Y);

    private static Vec2 ToFfiVec2(Vector2 value) => new() { X = value.X, Y = value.Y };

    private static FfiTransform2D ToFfiTransform(Vector2 position, float rotation, Vector2 scale)
    {
        return new FfiTransform2D
        {
            Position = new Vec2 { X = position.X, Y = position.Y },
            Rotation = rotation,
            Scale = new Vec2 { X = scale.X, Y = scale.Y },
        };
    }

    private static Vector2 Divide(Vector2 value, Vector2 divisor)
    {
        return new Vector2(divisor.X == 0f ? 0f : value.X / divisor.X, divisor.Y == 0f ? 0f : value.Y / divisor.Y);
    }

    private static Vector2 Rotate(Vector2 value, float radians)
    {
        float sin = MathF.Sin(radians);
        float cos = MathF.Cos(radians);
        return new Vector2(value.X * cos - value.Y * sin, value.X * sin + value.Y * cos);
    }
}
