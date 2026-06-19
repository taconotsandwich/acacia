namespace Acacia.Engine;

/// <summary>
/// Provides explicit local-space and world-space transform access for a node.
/// All access goes through FFI; read-your-writes during deferred script
/// dispatch is provided by the native read-through overlay.
/// </summary>
public sealed class Transform3D : Component3D
{
    internal readonly Entity _entity;

    internal Transform3D(Entity entity)
    {
        _entity = entity;
        Entity = new EntityRef(entity);
        Transform3D = this;
    }

    internal Transform3D(EntityRef entity)
        : this(entity.Inner)
    {
    }

    internal static Transform3D For(Entity entity)
    {
        return (Transform3D)(NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Transform3D,
            () => new Transform3D(entity)) ?? throw new InvalidOperationException(
            "Cannot create a Transform3D wrapper for a null entity."));
    }

    /// <summary>Whether this transform's node is still alive.</summary>
    public new bool IsAlive => EntityGuards.IsAlive(_entity);

    /// <summary>Get or set this node's world-space position.</summary>
    public System.Numerics.Vector3 WorldPosition
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                Vec3 v;
                var status = NativeMethods.acacia_entity_get_global_position_3d(_entity, (IntPtr)(&v));
                ThrowIfFailed(status, "Failed to read world position");
                return new System.Numerics.Vector3(v.X, v.Y, v.Z);
            }
        }
        set
        {
            EnsureAlive();
            if (TryGetParentWorldTransform(out var parentPosition, out var parentRotation, out var parentScale))
            {
                var unrotated = System.Numerics.Vector3.Transform(
                    value - parentPosition,
                    System.Numerics.Quaternion.Inverse(parentRotation));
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
            EnsureAlive();
            unsafe
            {
                Vec3 v;
                var status = NativeMethods.acacia_entity_get_position_3d(_entity, (IntPtr)(&v));
                ThrowIfFailed(status, "Failed to read local position");
                return new System.Numerics.Vector3(v.X, v.Y, v.Z);
            }
        }
        set
        {
            EnsureAlive();
            unsafe
            {
                var v = new Vec3 { X = value.X, Y = value.Y, Z = value.Z };
                var status = NativeMethods.acacia_entity_set_position_3d(_entity, (IntPtr)(&v));
                ThrowIfFailed(status, "Failed to write local position");
            }
        }
    }

    /// <summary>Get this node's full world-space transform.</summary>
    public (System.Numerics.Vector3 Position, System.Numerics.Quaternion Rotation, System.Numerics.Vector3 Scale) GetWorldTransform()
    {
        EnsureAlive();
        unsafe
        {
            FfiTransform3D t;
            var status = NativeMethods.acacia_entity_get_global_transform_3d(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read world transform");
            return FromFfiTransform(t);
        }
    }

    /// <summary>Get this node's full local-space transform.</summary>
    public (System.Numerics.Vector3 Position, System.Numerics.Quaternion Rotation, System.Numerics.Vector3 Scale) GetLocalTransform()
    {
        EnsureAlive();
        unsafe
        {
            FfiTransform3D t;
            var status = NativeMethods.acacia_entity_get_transform_3d(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to read local transform");
            return FromFfiTransform(t);
        }
    }

    /// <summary>Set this node's full local-space transform.</summary>
    public void SetLocalTransform(
        System.Numerics.Vector3 position,
        System.Numerics.Quaternion rotation,
        System.Numerics.Vector3 scale)
    {
        EnsureAlive();
        unsafe
        {
            var t = ToFfiTransform(position, rotation, scale);
            var status = NativeMethods.acacia_entity_set_transform_3d(_entity, (IntPtr)(&t));
            ThrowIfFailed(status, "Failed to write local transform");
        }
    }

    /// <summary>Set this node's full world-space transform.</summary>
    public void SetWorldPose(NodePose pose)
    {
        WorldPosition = pose.Position;
        WorldRotation = pose.Rotation;
        WorldScale = pose.Scale;
    }

    /// <summary>Set this node's full world-space 3D transform.</summary>
    public void SetWorldPose(NodePose3D pose)
    {
        WorldPosition = pose.Position;
        WorldRotation = pose.Rotation;
        WorldScale = pose.Scale;
    }

    public NodePose LocalPose
    {
        get
        {
            var (position, rotation, scale) = GetLocalTransform();
            return new NodePose(position, rotation, scale);
        }
        set => SetLocalTransform(value.Position, value.Rotation, value.Scale);
    }

    public NodePose WorldPose
    {
        get
        {
            var (position, rotation, scale) = GetWorldTransform();
            return new NodePose(position, rotation, scale);
        }
        set => SetWorldPose(value);
    }

    /// <summary>Get or set this node's world-space rotation.</summary>
    public System.Numerics.Quaternion WorldRotation
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                Quat q;
                var status = NativeMethods.acacia_entity_get_global_rotation_3d(_entity, (IntPtr)(&q));
                ThrowIfFailed(status, "Failed to read world rotation");
                return new System.Numerics.Quaternion(q.X, q.Y, q.Z, q.W);
            }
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
        if (direction.LengthSquared() < 1e-8f) return;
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
            localPoint.Z * scale.Z);
        return System.Numerics.Vector3.Transform(scaled, rotation) + position;
    }

    /// <summary>Transform a point from world space to local space.</summary>
    public System.Numerics.Vector3 InverseTransformPoint(System.Numerics.Vector3 worldPoint)
    {
        var (position, rotation, scale) = GetWorldTransform();
        var unrotated = System.Numerics.Vector3.Transform(
            worldPoint - position,
            System.Numerics.Quaternion.Inverse(rotation));
        return Divide(unrotated, scale);
    }

    public System.Numerics.Vector3 TransformDirection(System.Numerics.Vector3 localDirection) =>
        System.Numerics.Vector3.Transform(localDirection, WorldRotation);

    public System.Numerics.Vector3 InverseTransformDirection(System.Numerics.Vector3 worldDirection) =>
        System.Numerics.Vector3.Transform(
            worldDirection,
            System.Numerics.Quaternion.Inverse(WorldRotation));

    private bool TryGetParentWorldTransform(
        out System.Numerics.Vector3 position,
        out System.Numerics.Quaternion rotation,
        out System.Numerics.Vector3 scale)
    {
        var parent = NativeMethods.acacia_entity_get_parent(_entity);
        if (parent.Bits == 0)
        {
            position = default;
            rotation = System.Numerics.Quaternion.Identity;
            scale = System.Numerics.Vector3.One;
            return false;
        }

        unsafe
        {
            FfiTransform3D t;
            var status = NativeMethods.acacia_entity_get_global_transform_3d(parent, (IntPtr)(&t));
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

    private static (
        System.Numerics.Vector3 Position,
        System.Numerics.Quaternion Rotation,
        System.Numerics.Vector3 Scale) FromFfiTransform(FfiTransform3D t)
    {
        return (
            new System.Numerics.Vector3(t.Position.X, t.Position.Y, t.Position.Z),
            new System.Numerics.Quaternion(t.Rotation.X, t.Rotation.Y, t.Rotation.Z, t.Rotation.W),
            new System.Numerics.Vector3(t.Scale.X, t.Scale.Y, t.Scale.Z)
        );
    }

    private static FfiTransform3D ToFfiTransform(
        System.Numerics.Vector3 position,
        System.Numerics.Quaternion rotation,
        System.Numerics.Vector3 scale)
    {
        return new FfiTransform3D
        {
            Position = new Vec3 { X = position.X, Y = position.Y, Z = position.Z },
            Rotation = new Quat { X = rotation.X, Y = rotation.Y, Z = rotation.Z, W = rotation.W },
            Scale = new Vec3 { X = scale.X, Y = scale.Y, Z = scale.Z }
        };
    }

    private static System.Numerics.Vector3 Divide(System.Numerics.Vector3 value, System.Numerics.Vector3 divisor)
    {
        return new System.Numerics.Vector3(
            divisor.X == 0f ? 0f : value.X / divisor.X,
            divisor.Y == 0f ? 0f : value.Y / divisor.Y,
            divisor.Z == 0f ? 0f : value.Z / divisor.Z);
    }

    private static System.Numerics.Quaternion RotationFromForward(System.Numerics.Vector3 forward)
    {
        var up = System.Numerics.Vector3.UnitY;
        if (MathF.Abs(System.Numerics.Vector3.Dot(forward, up)) > 0.999f)
            up = System.Numerics.Vector3.UnitX;

        var right = System.Numerics.Vector3.Normalize(System.Numerics.Vector3.Cross(up, forward));
        up = System.Numerics.Vector3.Cross(forward, right);
        var mat = new System.Numerics.Matrix4x4(
            right.X, right.Y, right.Z, 0,
            up.X, up.Y, up.Z, 0,
            forward.X, forward.Y, forward.Z, 0,
            0, 0, 0, 1);
        return System.Numerics.Quaternion.CreateFromRotationMatrix(mat);
    }
}
