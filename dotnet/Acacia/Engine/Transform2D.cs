using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Provides explicit local-space and world-space 2D transform access for a node.
/// All access goes through FFI; read-your-writes during deferred script dispatch
/// is provided by the native read-through overlay.
/// </summary>
public sealed class Transform2D : Component2D
{
    public static class Fields
    {
        private const string ComponentName = "Transform2D";
        private const string ComponentKey = "acacia.core.Transform2D";

        public static readonly NodeOverrideField<Vector2> Position =
            NodeOverrideField.Vector2(ComponentName, "position", ComponentKey);

        public static readonly NodeOverrideField<float> Rotation =
            NodeOverrideField.Float(ComponentName, "rotation", ComponentKey);

        public static readonly NodeOverrideField<Vector2> Scale =
            NodeOverrideField.Vector2(ComponentName, "scale", ComponentKey);
    }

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
                NativeMethods.acacia_entity_get_position_2d(_entity, (IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
        set
        {
            EnsureAlive();
            unsafe
            {
                var v = new Vec2 { X = value.X, Y = value.Y };
                NativeMethods.acacia_entity_set_position_2d(_entity, (IntPtr)(&v));
            }
        }
    }

    /// <summary>Get this node's world-space 2D position.</summary>
    public Vector2 WorldPosition
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_entity_get_global_position_2d(_entity, (IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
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
                NativeMethods.acacia_entity_get_rotation_2d(_entity, (IntPtr)(&value));
                return value;
            }
        }
        set
        {
            EnsureAlive();
            unsafe
            {
                NativeMethods.acacia_entity_set_rotation_2d(_entity, (IntPtr)(&value));
            }
        }
    }

    /// <summary>Get this node's world-space rotation in radians.</summary>
    public float WorldRotation
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                float value;
                NativeMethods.acacia_entity_get_global_rotation_2d(_entity, (IntPtr)(&value));
                return value;
            }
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

    /// <summary>Get this node's world-space scale.</summary>
    public Vector2 WorldScale
    {
        get
        {
            var (_, _, scale) = GetWorldTransform();
            return scale;
        }
    }

    /// <summary>Get this node's full local-space 2D transform.</summary>
    public (Vector2 Position, float Rotation, Vector2 Scale) GetLocalTransform()
    {
        EnsureAlive();
        unsafe
        {
            FfiTransform2D t;
            NativeMethods.acacia_entity_get_transform_2d(_entity, (IntPtr)(&t));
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
            NativeMethods.acacia_entity_set_transform_2d(_entity, (IntPtr)(&t));
        }
    }

    /// <summary>Get this node's full world-space 2D transform.</summary>
    public (Vector2 Position, float Rotation, Vector2 Scale) GetWorldTransform()
    {
        EnsureAlive();
        unsafe
        {
            FfiTransform2D t;
            NativeMethods.acacia_entity_get_global_transform_2d(_entity, (IntPtr)(&t));
            return FromFfiTransform(t);
        }
    }

    private void EnsureAlive() => EntityGuards.EnsureAlive(_entity);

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
}
