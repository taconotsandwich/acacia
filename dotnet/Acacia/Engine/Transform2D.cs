using System.Buffers;
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Provides explicit local-space and world-space 2D transform access for a node.
/// All access goes through FFI; read-your-writes during deferred script dispatch
/// is provided by the native read-through overlay.
/// </summary>
public sealed class Transform2D : Component2D
{
    internal readonly Entity _entity;

    internal Transform2D(Entity entity)
    {
        _entity = entity;
        Entity = new EntityRef(entity);
        Transform2D = this;
    }

    internal Transform2D(EntityRef entity)
        : this(entity.Inner)
    {
    }

    internal static Transform2D For(Entity entity)
    {
        return (Transform2D)(NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Transform2D,
            () => new Transform2D(entity)) ?? throw new InvalidOperationException(
            "Cannot create a Transform2D wrapper for a null entity."));
    }

    /// <summary>Whether this transform's node is still alive.</summary>
    public new bool IsAlive => EntityGuards.IsAlive(_entity);

    /// <summary>Get or set this node's local-space 2D position.</summary>
    public Vector2 LocalPosition
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                Vec2 v;
                var status = NativeMethods.acacia_entity_get_position_2d(_entity, (IntPtr)(&v));
                ThrowIfFailed(status, "Failed to read local position");
                return new Vector2(v.X, v.Y);
            }
        }
        set
        {
            EnsureAlive();
            unsafe
            {
                var v = new Vec2 { X = value.X, Y = value.Y };
                var status = NativeMethods.acacia_entity_set_position_2d(_entity, (IntPtr)(&v));
                ThrowIfFailed(status, "Failed to write local position");
            }
        }
    }

    /// <summary>Get or set this node's world-space 2D position.</summary>
    public Vector2 WorldPosition
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                Vec2 v;
                var status = NativeMethods.acacia_entity_get_global_position_2d(_entity, (IntPtr)(&v));
                ThrowIfFailed(status, "Failed to read world position");
                return new Vector2(v.X, v.Y);
            }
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
            EnsureAlive();
            unsafe
            {
                float value;
                var status = NativeMethods.acacia_entity_get_rotation_2d(_entity, (IntPtr)(&value));
                ThrowIfFailed(status, "Failed to read local rotation");
                return value;
            }
        }
        set
        {
            EnsureAlive();
            unsafe
            {
                var status = NativeMethods.acacia_entity_set_rotation_2d(_entity, (IntPtr)(&value));
                ThrowIfFailed(status, "Failed to write local rotation");
            }
        }
    }

    /// <summary>Get or set this node's world-space rotation in radians.</summary>
    public float WorldRotation
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                float value;
                var status = NativeMethods.acacia_entity_get_global_rotation_2d(_entity, (IntPtr)(&value));
                ThrowIfFailed(status, "Failed to read world rotation");
                return value;
            }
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
        unsafe
        {
            FfiTransform2D t;
            var status = NativeMethods.acacia_entity_get_transform_2d(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read local transform");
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
            var status = NativeMethods.acacia_entity_set_transform_2d(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to write local transform");
        }
    }

    /// <summary>Read local-space positions for a batch of 2D transforms.</summary>
    public static void GetLocalPositions(ReadOnlySpan<Transform2D> transforms, Span<Vector2> positions)
    {
        var count = transforms.Length;
        if (positions.Length < count)
            throw new ArgumentException("Destination position span is shorter than the transform batch.", nameof(positions));
        if (count == 0)
            return;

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
                    var status = NativeMethods.acacia_entity_get_position_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void SetLocalPositions(ReadOnlySpan<Transform2D> transforms, ReadOnlySpan<Vector2> positions)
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
                    var status = NativeMethods.acacia_entity_set_position_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void GetLocalRotations(ReadOnlySpan<Transform2D> transforms, Span<float> rotations)
    {
        var count = transforms.Length;
        if (rotations.Length < count)
            throw new ArgumentException("Destination rotation span is shorter than the transform batch.", nameof(rotations));
        if (count == 0)
            return;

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
                    var status = NativeMethods.acacia_entity_get_rotation_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void SetLocalRotations(ReadOnlySpan<Transform2D> transforms, ReadOnlySpan<float> rotations)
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
                    var status = NativeMethods.acacia_entity_set_rotation_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void GetWorldPositions(ReadOnlySpan<Transform2D> transforms, Span<Vector2> positions)
    {
        var count = transforms.Length;
        if (positions.Length < count)
            throw new ArgumentException("Destination position span is shorter than the transform batch.", nameof(positions));
        if (count == 0)
            return;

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
                    var status = NativeMethods.acacia_entity_get_global_position_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)positionPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void GetWorldRotations(ReadOnlySpan<Transform2D> transforms, Span<float> rotations)
    {
        var count = transforms.Length;
        if (rotations.Length < count)
            throw new ArgumentException("Destination rotation span is shorter than the transform batch.", nameof(rotations));
        if (count == 0)
            return;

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
                    var status = NativeMethods.acacia_entity_get_global_rotation_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)rotationPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void SetLocalTransforms(
        ReadOnlySpan<Transform2D> transforms,
        ReadOnlySpan<(Vector2 Position, float Rotation, Vector2 Scale)> poses)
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
                entities[i] = transform._entity;
                ffiTransforms[i] = ToFfiTransform(poses[i].Position, poses[i].Rotation, poses[i].Scale);
            }

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (FfiTransform2D* transformPtr = ffiTransforms)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_entity_set_transform_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)transformPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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
    public static void GetWorldTransforms(
        ReadOnlySpan<Transform2D> transforms,
        Span<(Vector2 Position, float Rotation, Vector2 Scale)> poses)
    {
        var count = transforms.Length;
        if (poses.Length < count)
            throw new ArgumentException("Destination pose span is shorter than the transform batch.", nameof(poses));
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
                entities[i] = transform._entity;
            }

            unsafe
            {
                fixed (Entity* entityPtr = entities)
                fixed (FfiTransform2D* transformPtr = ffiTransforms)
                fixed (StatusCode* statusPtr = statuses)
                {
                    var status = NativeMethods.acacia_entity_get_global_transform_2d_batch(
                        (IntPtr)entityPtr,
                        (IntPtr)transformPtr,
                        (IntPtr)statusPtr,
                        (UIntPtr)count);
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

    /// <summary>Get this node's full world-space 2D transform.</summary>
    public (Vector2 Position, float Rotation, Vector2 Scale) GetWorldTransform()
    {
        EnsureAlive();
        unsafe
        {
            FfiTransform2D t;
            var status = NativeMethods.acacia_entity_get_global_transform_2d(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read world transform");
            return FromFfiTransform(t);
        }
    }

    private bool TryGetParentWorldTransform(
        out Vector2 position,
        out float rotation,
        out Vector2 scale)
    {
        var parent = NativeMethods.acacia_entity_get_parent(_entity);
        if (parent.Bits == 0)
        {
            position = default;
            rotation = 0f;
            scale = Vector2.One;
            return false;
        }

        unsafe
        {
            FfiTransform2D t;
            var status = NativeMethods.acacia_entity_get_global_transform_2d(parent, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read parent world transform");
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

    private static void FillEntityBatch(ReadOnlySpan<Transform2D> transforms, Span<Entity> entities)
    {
        for (var i = 0; i < transforms.Length; i++)
        {
            var transform = transforms[i];
            if (transform is null)
                throw new ArgumentException("Transform batch contains a null transform.", nameof(transforms));
            entities[i] = transform._entity;
        }
    }

    private static (Vector2 Position, float Rotation, Vector2 Scale) FromFfiTransform(FfiTransform2D t)
    {
        return (
            new Vector2(t.Position.X, t.Position.Y),
            t.Rotation,
            new Vector2(t.Scale.X, t.Scale.Y)
        );
    }

    private static Vector2 FromFfiVec2(Vec2 value) =>
        new(value.X, value.Y);

    private static Vec2 ToFfiVec2(Vector2 value) =>
        new() { X = value.X, Y = value.Y };

    private static FfiTransform2D ToFfiTransform(Vector2 position, float rotation, Vector2 scale)
    {
        return new FfiTransform2D
        {
            Position = new Vec2 { X = position.X, Y = position.Y },
            Rotation = rotation,
            Scale = new Vec2 { X = scale.X, Y = scale.Y }
        };
    }

    private static Vector2 Divide(Vector2 value, Vector2 divisor)
    {
        return new Vector2(
            divisor.X == 0f ? 0f : value.X / divisor.X,
            divisor.Y == 0f ? 0f : value.Y / divisor.Y);
    }

    private static Vector2 Rotate(Vector2 value, float radians)
    {
        float sin = MathF.Sin(radians);
        float cos = MathF.Cos(radians);
        return new Vector2(
            value.X * cos - value.Y * sin,
            value.X * sin + value.Y * cos);
    }
}
