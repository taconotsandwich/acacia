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
    internal readonly Entity _entity;

    internal Transform2D(Entity entity)
    {
        _entity = entity;
        Entity = new EntityRef(entity);
        Transform2D = this;
    }

    internal Transform2D(EntityRef entity)
        : this(entity.Inner) { }

    internal static Transform2D For(Entity entity)
    {
        return (Transform2D)(
            NativeComponentCache.GetOrCreate(entity, ManagedComponentKind.Transform2D, () => new Transform2D(entity))
            ?? throw new InvalidOperationException("Cannot create a Transform2D wrapper for a null entity.")
        );
    }

    /// <summary>Whether this transform's node is still alive.</summary>
    public new bool IsAlive => EntityGuards.IsAlive(_entity);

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
        if (TransformFrameCache.TryReadLocal2D(_entity, out var cached))
            return FromFfiTransform(cached);

        unsafe
        {
            FfiTransform2D t;
            var status = NativeMethods.acacia_transform2d_get(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read local transform");
            TransformFrameCache.StoreLocal2D(_entity, t);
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
            if (TransformFrameCache.TryQueueLocal2D(_entity, t))
                return;

            var status = NativeMethods.acacia_transform2d_set(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to write local transform");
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

        TransformFrameCache.FlushCommittedPhaseWritesForNativeRead();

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

        TransformFrameCache.FlushCommittedPhaseWritesForNativeRead();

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
}
