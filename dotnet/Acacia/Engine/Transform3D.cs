using System.Buffers;

namespace Acacia.Engine;

/// <summary>
/// Provides explicit local-space and world-space transform access for a node.
/// All access goes through FFI; read-your-writes during deferred script
/// dispatch is provided by the native read-through overlay.
/// </summary>
public sealed partial class Transform3D : Component3D
{
    internal readonly Entity _entity;

    internal Transform3D(Entity entity)
    {
        _entity = entity;
        Entity = new EntityRef(entity);
        Transform3D = this;
    }

    internal Transform3D(EntityRef entity)
        : this(entity.Inner) { }

    internal static Transform3D For(Entity entity)
    {
        return (Transform3D)(
            NativeComponentCache.GetOrCreate(entity, ManagedComponentKind.Transform3D, () => new Transform3D(entity))
            ?? throw new InvalidOperationException("Cannot create a Transform3D wrapper for a null entity.")
        );
    }

    /// <summary>Whether this transform's node is still alive.</summary>
    public new bool IsAlive => EntityGuards.IsAlive(_entity);

    /// <summary>Get or set this node's world-space position.</summary>
    public System.Numerics.Vector3 WorldPosition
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
                var unrotated = System.Numerics.Vector3.Transform(
                    value - parentPosition,
                    System.Numerics.Quaternion.Inverse(parentRotation)
                );
                LocalPosition = Divide(unrotated, parentScale);
                return;
            }
            LocalPosition = value;
        }
    }

    /// <summary>Get or set this node's local-space position relative to its parent.</summary>
    public System.Numerics.Vector3 LocalPosition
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

    /// <summary>Get this node's full world-space transform.</summary>
    public (
        System.Numerics.Vector3 Position,
        System.Numerics.Quaternion Rotation,
        System.Numerics.Vector3 Scale
    ) GetWorldTransform()
    {
        EnsureAlive();
        if (TransformFrameCache.TryReadWorld3D(_entity, out var cached))
            return FromFfiTransform(cached);

        unsafe
        {
            FfiTransform3D t;
            var status = NativeMethods.acacia_transform3d_get_world(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read world transform");
            TransformFrameCache.StoreWorld3D(_entity, t);
            return FromFfiTransform(t);
        }
    }

    /// <summary>Get this node's full local-space transform.</summary>
    public (
        System.Numerics.Vector3 Position,
        System.Numerics.Quaternion Rotation,
        System.Numerics.Vector3 Scale
    ) GetLocalTransform()
    {
        EnsureAlive();
        if (TransformFrameCache.TryReadLocal3D(_entity, out var cached))
            return FromFfiTransform(cached);

        unsafe
        {
            FfiTransform3D t;
            var status = NativeMethods.acacia_transform3d_get(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read local transform");
            TransformFrameCache.StoreLocal3D(_entity, t);
            return FromFfiTransform(t);
        }
    }

    /// <summary>Set this node's full local-space transform.</summary>
    public void SetLocalTransform(
        System.Numerics.Vector3 position,
        System.Numerics.Quaternion rotation,
        System.Numerics.Vector3 scale
    )
    {
        EnsureAlive();
        unsafe
        {
            var t = ToFfiTransform(position, rotation, scale);
            if (TransformFrameCache.TryQueueLocal3D(_entity, t))
                return;

            var status = NativeMethods.acacia_transform3d_set(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to write local transform");
        }
    }

    /// <summary>Set the full local-space pose without its jump contributing object motion.</summary>
    /// <exception cref="InvalidOperationException">
    /// The render motion snapshot is already in use. No teleport pose is applied;
    /// retry before the next render preparation.
    /// </exception>
    public void Teleport(
        System.Numerics.Vector3 position,
        System.Numerics.Quaternion rotation,
        System.Numerics.Vector3 scale
    )
    {
        EnsureAlive();
        TransformFrameCache.CommitPendingWritesForTeleport();
        unsafe
        {
            var transform = ToFfiTransform(position, rotation, scale);
            var status = NativeMethods.acacia_transform3d_teleport(_entity, (IntPtr)(&transform));
            ThrowIfFailed(status, "Failed to teleport local transform");
            TransformFrameCache.RecordTeleport3D(_entity, transform);
        }
    }

    /// <summary>Read local-space positions for a batch of 3D transforms.</summary>
    internal static void GetLocalPositions(
        ReadOnlySpan<Transform3D> transforms,
        Span<System.Numerics.Vector3> positions
    )
    {
        var count = transforms.Length;
        if (positions.Length < count)
            throw new ArgumentException(
                "Destination position span is shorter than the transform batch.",
                nameof(positions)
            );
        if (count == 0)
            return;

        TransformFrameCache.FlushCommittedPhaseWritesForNativeRead();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiPositions = ArrayPool<Vec3>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Vec3* positionPtr = ffiPositions)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform3d_get_position_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read local position batch");
                }
            }

            for (var i = 0; i < count; i++)
                positions[i] = FromFfiVec3(ffiPositions[i]);
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Vec3>.Shared.Return(ffiPositions);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set local-space positions for a batch of 3D transforms.</summary>
    internal static void SetLocalPositions(
        ReadOnlySpan<Transform3D> transforms,
        ReadOnlySpan<System.Numerics.Vector3> positions
    )
    {
        if (transforms.Length != positions.Length)
            throw new ArgumentException("Transform and position batches must have the same length.", nameof(positions));

        var count = transforms.Length;
        if (count == 0)
            return;

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiPositions = ArrayPool<Vec3>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));
            for (var i = 0; i < count; i++)
                ffiPositions[i] = ToFfiVec3(positions[i]);

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Vec3* positionPtr = ffiPositions)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform3d_set_position_batch(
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
            ArrayPool<Vec3>.Shared.Return(ffiPositions);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Read world-space positions for a batch of 3D transforms.</summary>
    internal static void GetWorldPositions(
        ReadOnlySpan<Transform3D> transforms,
        Span<System.Numerics.Vector3> positions
    )
    {
        var count = transforms.Length;
        if (positions.Length < count)
            throw new ArgumentException(
                "Destination position span is shorter than the transform batch.",
                nameof(positions)
            );
        if (count == 0)
            return;

        TransformFrameCache.FlushCommittedPhaseWritesForNativeRead();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiPositions = ArrayPool<Vec3>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Vec3* positionPtr = ffiPositions)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform3d_get_world_position_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read world position batch");
                }
            }

            for (var i = 0; i < count; i++)
                positions[i] = FromFfiVec3(ffiPositions[i]);
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Vec3>.Shared.Return(ffiPositions);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Read world-space rotations for a batch of 3D transforms.</summary>
    internal static void GetWorldRotations(
        ReadOnlySpan<Transform3D> transforms,
        Span<System.Numerics.Quaternion> rotations
    )
    {
        var count = transforms.Length;
        if (rotations.Length < count)
            throw new ArgumentException(
                "Destination rotation span is shorter than the transform batch.",
                nameof(rotations)
            );
        if (count == 0)
            return;

        TransformFrameCache.FlushCommittedPhaseWritesForNativeRead();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiRotations = ArrayPool<Quat>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            FillEntityBatch(transforms, entities.AsSpan(0, count));

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (Quat* rotationPtr = ffiRotations)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform3d_get_world_rotation_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read world rotation batch");
                }
            }

            for (var i = 0; i < count; i++)
                rotations[i] = FromFfiQuat(ffiRotations[i]);
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<Quat>.Shared.Return(ffiRotations);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set full local-space transforms for a batch of 3D transforms.</summary>
    internal static void SetLocalPoses(ReadOnlySpan<Transform3D> transforms, ReadOnlySpan<NodePose3D> poses)
    {
        if (transforms.Length != poses.Length)
            throw new ArgumentException("Transform and pose batches must have the same length.", nameof(poses));

        var count = transforms.Length;
        if (count == 0)
            return;

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiTransforms = ArrayPool<FfiTransform3D>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            for (var i = 0; i < count; i++)
            {
                var transform = transforms[i];
                if (transform is null)
                    throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
                entities[i] = transform._entity;
                ffiTransforms[i] = ToFfiTransform(poses[i].Position, poses[i].Rotation, poses[i].Scale);
            }

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (FfiTransform3D* transformPtr = ffiTransforms)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform3d_set_batch(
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
            ArrayPool<FfiTransform3D>.Shared.Return(ffiTransforms);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Read full world-space transforms for a batch of 3D transforms.</summary>
    internal static void GetWorldPoses(ReadOnlySpan<Transform3D> transforms, Span<NodePose3D> poses)
    {
        var count = transforms.Length;
        if (poses.Length < count)
            throw new ArgumentException("Destination pose span is shorter than the transform batch.", nameof(poses));
        if (count == 0)
            return;

        TransformFrameCache.FlushCommittedPhaseWritesForNativeRead();

        var entities = ArrayPool<Entity>.Shared.Rent(count);
        var ffiTransforms = ArrayPool<FfiTransform3D>.Shared.Rent(count);
        var statuses = ArrayPool<StatusCode>.Shared.Rent(count);
        try
        {
            for (var i = 0; i < count; i++)
            {
                var transform = transforms[i];
                if (transform is null)
                    throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
                entities[i] = transform._entity;
            }

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (FfiTransform3D* transformPtr = ffiTransforms)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_transform3d_get_world_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)transformPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count
                    );
                    ThrowIfBatchFailed(status, statuses.AsSpan(0, count), "Failed to read world transform batch");
                }
            }

            for (var i = 0; i < count; i++)
            {
                var (position, rotation, scale) = FromFfiTransform(ffiTransforms[i]);
                poses[i] = new NodePose3D(position, rotation, scale);
            }
        }
        finally
        {
            ArrayPool<StatusCode>.Shared.Return(statuses);
            ArrayPool<FfiTransform3D>.Shared.Return(ffiTransforms);
            ArrayPool<Entity>.Shared.Return(entities);
        }
    }

    /// <summary>Set this node's full world-space 3D transform.</summary>
    public void SetWorldPose(NodePose3D pose)
    {
        EnsureAlive();
        if (TryGetParentWorldTransform(out var parentPosition, out var parentRotation, out var parentScale))
        {
            var localPosition = Divide(
                System.Numerics.Vector3.Transform(
                    pose.Position - parentPosition,
                    System.Numerics.Quaternion.Inverse(parentRotation)
                ),
                parentScale
            );
            var localRotation = System.Numerics.Quaternion.Inverse(parentRotation) * pose.Rotation;
            var localScale = Divide(pose.Scale, parentScale);
            SetLocalTransform(localPosition, localRotation, localScale);
            return;
        }

        SetLocalTransform(pose.Position, pose.Rotation, pose.Scale);
    }

    public NodePose3D LocalPose
    {
        get
        {
            var (position, rotation, scale) = GetLocalTransform();
            return new NodePose3D(position, rotation, scale);
        }
        set => SetLocalTransform(value.Position, value.Rotation, value.Scale);
    }

    public NodePose3D WorldPose
    {
        get
        {
            var (position, rotation, scale) = GetWorldTransform();
            return new NodePose3D(position, rotation, scale);
        }
        set => SetWorldPose(value);
    }

    /// <summary>Get or set this node's world-space rotation.</summary>
    public System.Numerics.Quaternion WorldRotation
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
                LocalRotation = System.Numerics.Quaternion.Inverse(parentRotation) * value;
                return;
            }
            LocalRotation = value;
        }
    }

    /// <summary>Get or set this node's local-space rotation relative to its parent.</summary>
    public System.Numerics.Quaternion LocalRotation
    {
        get
        {
            EnsureAlive();
            var (_, rotation, _) = GetLocalTransform();
            return rotation;
        }
        set
        {
            EnsureAlive();
            var (position, _, scale) = GetLocalTransform();
            SetLocalTransform(position, value, scale);
        }
    }

    /// <summary>Get or set this node's world-space scale.</summary>
    public System.Numerics.Vector3 WorldScale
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

    /// <summary>Get or set this node's local-space scale relative to its parent.</summary>
    public System.Numerics.Vector3 LocalScale
    {
        get
        {
            EnsureAlive();
            var (_, _, scale) = GetLocalTransform();
            return scale;
        }
        set
        {
            EnsureAlive();
            var (position, rotation, _) = GetLocalTransform();
            SetLocalTransform(position, rotation, value);
        }
    }

    /// <summary>The world-space forward direction for this node's local +Z axis.</summary>
    public System.Numerics.Vector3 Forward =>
        System.Numerics.Vector3.Transform(System.Numerics.Vector3.UnitZ, WorldRotation);

    /// <summary>The world-space right direction for this node's local +X axis.</summary>
    public System.Numerics.Vector3 Right =>
        System.Numerics.Vector3.Transform(System.Numerics.Vector3.UnitX, WorldRotation);

    /// <summary>The world-space up direction for this node's local +Y axis.</summary>
    public System.Numerics.Vector3 Up =>
        System.Numerics.Vector3.Transform(System.Numerics.Vector3.UnitY, WorldRotation);

    /// <summary>Rotate so that the local forward (+Z) points toward the given world-space target.</summary>
    public void LookAt(System.Numerics.Vector3 worldTarget)
    {
        var direction = worldTarget - WorldPosition;
        if (direction.LengthSquared() < 1e-8f)
            return;
        WorldRotation = RotationFromForward(System.Numerics.Vector3.Normalize(direction));
    }

    /// <summary>Move this node by a local-space offset.</summary>
    public void MoveLocal(System.Numerics.Vector3 localOffset) => LocalPosition += localOffset;

    /// <summary>Move this node by a world-space offset.</summary>
    public void MoveWorld(System.Numerics.Vector3 worldOffset) => WorldPosition += worldOffset;

    /// <summary>Apply an additional local-space rotation.</summary>
    public void RotateLocal(System.Numerics.Quaternion rotation) => LocalRotation = rotation * LocalRotation;

    /// <summary>Apply an additional world-space rotation.</summary>
    public void RotateWorld(System.Numerics.Quaternion rotation) => WorldRotation = rotation * WorldRotation;

    /// <summary>Transform a point from local space to world space.</summary>
    public System.Numerics.Vector3 TransformPoint(System.Numerics.Vector3 localPoint)
    {
        var (position, rotation, scale) = GetWorldTransform();
        var scaled = new System.Numerics.Vector3(
            localPoint.X * scale.X,
            localPoint.Y * scale.Y,
            localPoint.Z * scale.Z
        );
        return System.Numerics.Vector3.Transform(scaled, rotation) + position;
    }

    /// <summary>Transform a point from world space to local space.</summary>
    public System.Numerics.Vector3 InverseTransformPoint(System.Numerics.Vector3 worldPoint)
    {
        var (position, rotation, scale) = GetWorldTransform();
        var unrotated = System.Numerics.Vector3.Transform(
            worldPoint - position,
            System.Numerics.Quaternion.Inverse(rotation)
        );
        return Divide(unrotated, scale);
    }

    public System.Numerics.Vector3 TransformDirection(System.Numerics.Vector3 localDirection) =>
        System.Numerics.Vector3.Transform(localDirection, WorldRotation);

    public System.Numerics.Vector3 InverseTransformDirection(System.Numerics.Vector3 worldDirection) =>
        System.Numerics.Vector3.Transform(worldDirection, System.Numerics.Quaternion.Inverse(WorldRotation));

    private bool TryGetParentWorldTransform(
        out System.Numerics.Vector3 position,
        out System.Numerics.Quaternion rotation,
        out System.Numerics.Vector3 scale
    )
    {
        var parent = NativeMethods.acacia_entity_get_parent(_entity);
        // A general parent has no world pose: this node is a transform root.
        if (parent.Bits == 0 || Node.IsGeneralNode(parent))
        {
            position = default;
            rotation = System.Numerics.Quaternion.Identity;
            scale = System.Numerics.Vector3.One;
            return false;
        }

        unsafe
        {
            FfiTransform3D t;
            if (TransformFrameCache.TryReadWorld3D(parent, out t))
            {
                (position, rotation, scale) = FromFfiTransform(t);
                return true;
            }

            var status = NativeMethods.acacia_transform3d_get_world(parent, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read parent world transform");
            TransformFrameCache.StoreWorld3D(parent, t);
            (position, rotation, scale) = FromFfiTransform(t);
            return true;
        }
    }

    private void EnsureAlive() => EntityGuards.EnsureAlive(_entity);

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

    private static void FillEntityBatch(ReadOnlySpan<Transform3D> transforms, Span<Entity> entities)
    {
        for (var i = 0; i < transforms.Length; i++)
        {
            var transform = transforms[i];
            if (transform is null)
                throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
            entities[i] = transform._entity;
        }
    }

    private static (
        System.Numerics.Vector3 Position,
        System.Numerics.Quaternion Rotation,
        System.Numerics.Vector3 Scale
    ) FromFfiTransform(FfiTransform3D t)
    {
        return (
            new System.Numerics.Vector3(t.Position.X, t.Position.Y, t.Position.Z),
            new System.Numerics.Quaternion(t.Rotation.X, t.Rotation.Y, t.Rotation.Z, t.Rotation.W),
            new System.Numerics.Vector3(t.Scale.X, t.Scale.Y, t.Scale.Z)
        );
    }

    private static System.Numerics.Vector3 FromFfiVec3(Vec3 value) => new(value.X, value.Y, value.Z);

    private static System.Numerics.Quaternion FromFfiQuat(Quat value) => new(value.X, value.Y, value.Z, value.W);

    private static Vec3 ToFfiVec3(System.Numerics.Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    private static FfiTransform3D ToFfiTransform(
        System.Numerics.Vector3 position,
        System.Numerics.Quaternion rotation,
        System.Numerics.Vector3 scale
    )
    {
        return new FfiTransform3D
        {
            Position = new Vec3
            {
                X = position.X,
                Y = position.Y,
                Z = position.Z,
            },
            Rotation = new Quat
            {
                X = rotation.X,
                Y = rotation.Y,
                Z = rotation.Z,
                W = rotation.W,
            },
            Scale = new Vec3
            {
                X = scale.X,
                Y = scale.Y,
                Z = scale.Z,
            },
        };
    }

    private static System.Numerics.Vector3 Divide(System.Numerics.Vector3 value, System.Numerics.Vector3 divisor)
    {
        return new System.Numerics.Vector3(
            divisor.X == 0f ? 0f : value.X / divisor.X,
            divisor.Y == 0f ? 0f : value.Y / divisor.Y,
            divisor.Z == 0f ? 0f : value.Z / divisor.Z
        );
    }

    private static System.Numerics.Quaternion RotationFromForward(System.Numerics.Vector3 forward)
    {
        var up = System.Numerics.Vector3.UnitY;
        if (MathF.Abs(System.Numerics.Vector3.Dot(forward, up)) > 0.999f)
            up = System.Numerics.Vector3.UnitX;

        var right = System.Numerics.Vector3.Normalize(System.Numerics.Vector3.Cross(up, forward));
        up = System.Numerics.Vector3.Cross(forward, right);
        var mat = new System.Numerics.Matrix4x4(
            right.X,
            right.Y,
            right.Z,
            0,
            up.X,
            up.Y,
            up.Z,
            0,
            forward.X,
            forward.Y,
            forward.Z,
            0,
            0,
            0,
            0,
            1
        );
        return System.Numerics.Quaternion.CreateFromRotationMatrix(mat);
    }
}
