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
}
