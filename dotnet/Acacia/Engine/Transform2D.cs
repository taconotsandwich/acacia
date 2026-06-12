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

    private static (Vector2 Position, float Rotation, Vector2 Scale) FromFfiTransform(FfiTransform2D t)
    {
        return (
            new Vector2(t.Position.X, t.Position.Y),
            t.Rotation,
            new Vector2(t.Scale.X, t.Scale.Y)
        );
    }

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
