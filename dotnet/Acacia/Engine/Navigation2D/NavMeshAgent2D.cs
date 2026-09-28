#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>2D path-following agent driven by the navigation runtime.</summary>
public sealed partial class NavMeshAgent2D : Component2D
{
    private int _agentTypeId;
    private float _speed = 3.5f;
    private float _angularSpeed = 120.0f;
    private float _acceleration = 8.0f;
    private float _stoppingDistance = 0.1f;
    private float _radius = 0.5f;
    private int _avoidancePriority = 50;

    internal NavMeshAgent2D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform2D = Transform2D.For(entity.Inner);
    }

    public int AgentTypeId
    {
        get => _agentTypeId;
        set => _agentTypeId = checked((int)NavigationGuards.RequireAgentTypeId(value, nameof(value)));
    }

    [Range(0f, 50f)]
    public float Speed
    {
        get => _speed;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _speed = value;
        }
    }

    [Range(0f, 720f)]
    public float AngularSpeed
    {
        get => _angularSpeed;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _angularSpeed = value;
        }
    }

    [Range(0f, 100f)]
    public float Acceleration
    {
        get => _acceleration;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _acceleration = value;
        }
    }

    [Range(0f, 10f)]
    public float StoppingDistance
    {
        get => _stoppingDistance;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _stoppingDistance = value;
        }
    }

    [Range(0f, 5f)]
    public float Radius
    {
        get => _radius;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _radius = value;
        }
    }

    public bool AvoidanceEnabled { get; set; } = true;

    [Range(0, 99)]
    public int AvoidancePriority
    {
        get => _avoidancePriority;
        set
        {
            if (value is < 0 or > 99)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Avoidance priority must be between 0 and 99.");
            _avoidancePriority = value;
        }
    }

    public bool AutoBraking { get; set; } = true;

    [HideInInspector]
    public Vector2 Velocity => ReadVector(NativeMethods.acacia_nav_agent2d_get_velocity, nameof(Velocity));

    [HideInInspector]
    public Vector2 DesiredVelocity => ReadVector(
        NativeMethods.acacia_nav_agent2d_get_desired_velocity,
        nameof(DesiredVelocity));

    [HideInInspector]
    public bool HasPath => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent2d_has_path(Entity.Inner),
        nameof(HasPath));

    [HideInInspector]
    public bool PathPending => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent2d_path_pending(Entity.Inner),
        nameof(PathPending));

    [HideInInspector]
    public bool HasReachedDestination => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent2d_has_reached(Entity.Inner),
        nameof(HasReachedDestination));

    [HideInInspector]
    public Vector2 Destination
    {
        get
        {
            unsafe
            {
                Vec2 d;
                byte ok = NativeMethods.acacia_nav_agent2d_get_destination(Entity.Inner, (IntPtr)(&d));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(Destination)))
                    throw new InvalidOperationException("NavMeshAgent2D destination is not set.");
                var destination = new Vector2(d.X, d.Y);
                NavigationGuards.RequireFinite(destination, nameof(Destination));
                return destination;
            }
        }
    }

    [HideInInspector]
    public float RemainingDistance
    {
        get
        {
            float distance = NativeMethods.acacia_nav_agent2d_remaining_distance(Entity.Inner);
            NavigationGuards.RequireNonNegative(distance, nameof(RemainingDistance));
            return distance;
        }
    }

    [HideInInspector]
    public NavPath2D Path
    {
        get
        {
            unsafe
            {
                uint capacity = 64;
                while (capacity > 0)
                {
                    var ffiBuf = new Vec2[capacity];
                    uint count = 0;
                    byte isComplete = 0;
                    float totalLength = 0f;
                    int written;
                    fixed (Vec2* ptr = ffiBuf)
                    {
                        written = NativeMethods.acacia_nav_agent2d_get_path(
                            Entity.Inner,
                            (IntPtr)ptr,
                            capacity,
                            (IntPtr)(&count),
                            (IntPtr)(&isComplete),
                            (IntPtr)(&totalLength));
                    }
                    if (written == NavigationGuards.TruncatedCode)
                    {
                        if (capacity > uint.MaxValue / 2)
                            throw new InvalidOperationException("NavMeshAgent2D path capacity exceeded uint range.");
                        capacity *= 2;
                        continue;
                    }
                    if (written < 0)
                        throw new InvalidOperationException(
                            NativeErrors.Describe($"NavMeshAgent2D path read failed (rc={written})"));
                    if (count == 0)
                        return NavPath2D.Empty;

                    var waypoints = new Vector2[written];
                    for (int i = 0; i < written; i++)
                        waypoints[i] = new Vector2(ffiBuf[i].X, ffiBuf[i].Y);
                    NavigationGuards.RequireNonNegative(totalLength, nameof(Path));
                    return new NavPath2D(
                        waypoints,
                        NavigationGuards.ReadBoolByte(isComplete, nameof(Path)),
                        totalLength);
                }
                throw new InvalidOperationException("NavMeshAgent2D path capacity exceeded uint range.");
            }
        }
    }

    public bool SetDestination(Vector2 target)
    {
        NavigationGuards.RequireFinite(target, nameof(target));
        var ffi = new Vec2 { X = target.X, Y = target.Y };
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_agent2d_set_destination(Entity.Inner, ffi),
            nameof(SetDestination));
    }

    public void ResetPath() =>
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_reset_path(Entity.Inner),
            "NavMeshAgent2D path reset failed");

    public void Warp(Vector2 position)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        var ffi = new Vec2 { X = position.X, Y = position.Y };
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_warp(Entity.Inner, ffi),
            "NavMeshAgent2D warp failed");
    }

    public void Move(Vector2 offset)
    {
        NavigationGuards.RequireFinite(offset, nameof(offset));
        var ffi = new Vec2 { X = offset.X, Y = offset.Y };
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_move(Entity.Inner, ffi),
            "NavMeshAgent2D move failed");
    }

    private unsafe Vector2 ReadVector(Func<Entity, IntPtr, byte> query, string name)
    {
        Vec2 v;
        byte ok = query(Entity.Inner, (IntPtr)(&v));
        if (NavigationGuards.ReadBoolByte(ok, name))
        {
            var value = new Vector2(v.X, v.Y);
            NavigationGuards.RequireFinite(value, name);
            return value;
        }
        throw new InvalidOperationException(NativeErrors.Describe($"{name} read failed"));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
