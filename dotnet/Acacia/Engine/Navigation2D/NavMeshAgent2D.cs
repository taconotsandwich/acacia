#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>2D path-following agent driven by the navigation runtime.</summary>
public sealed partial class NavMeshAgent2D : Component2D
{
    private NavAgentTypeId _agentTypeId;
    private float _speed = 3.5f;
    private float _angularSpeed = 120f * AcaciaMath.Deg2Rad;
    private float _acceleration = 8.0f;
    private float _stoppingDistance = 0.1f;
    private float _radius = 0.5f;
    private int _avoidancePriority = 50;

    internal NavMeshAgent2D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform2D = Transform2D.For(entity);
    }

    public NavAgentTypeId AgentTypeId
    {
        get => _agentTypeId;
        set => _agentTypeId = value;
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

    /// <summary>Angular speed in radians per second; 120 degrees per second by default.</summary>
    [Range(0f, 720f * AcaciaMath.Deg2Rad)]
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
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "Avoidance priority must be between 0 and 99."
                );
            _avoidancePriority = value;
        }
    }

    public bool AutoBraking { get; set; } = true;

    [HideInInspector]
    public Vector2 Velocity =>
        NavigationGuards.ReadVec2(NativeMethods.acacia_nav_agent2d_get_velocity, Entity, nameof(Velocity));

    [HideInInspector]
    public Vector2 DesiredVelocity =>
        NavigationGuards.ReadVec2(
            NativeMethods.acacia_nav_agent2d_get_desired_velocity,
            Entity,
            nameof(DesiredVelocity)
        );

    [HideInInspector]
    public bool HasPath =>
        NavigationGuards.ReadBoolByte(NativeMethods.acacia_nav_agent2d_has_path(Entity), nameof(HasPath));

    [HideInInspector]
    public bool PathPending =>
        NavigationGuards.ReadBoolByte(NativeMethods.acacia_nav_agent2d_path_pending(Entity), nameof(PathPending));

    [HideInInspector]
    public bool HasReachedDestination =>
        NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_agent2d_has_reached(Entity),
            nameof(HasReachedDestination)
        );

    [HideInInspector]
    public Vector2 Destination =>
        NavigationGuards.ReadVec2(
            NativeMethods.acacia_nav_agent2d_get_destination,
            Entity,
            nameof(Destination),
            "NavMeshAgent2D destination is not set."
        );

    [HideInInspector]
    public uint PathGeneration =>
        NavigationGuards.ReadUInt32(
            NativeMethods.acacia_nav_agent2d_get_path_generation,
            Entity,
            nameof(PathGeneration)
        );

    [HideInInspector]
    public float RemainingDistance
    {
        get
        {
            float distance = NativeMethods.acacia_nav_agent2d_remaining_distance(Entity);
            NavigationGuards.RequireNonNegative(distance, nameof(RemainingDistance));
            return distance;
        }
    }

    [HideInInspector]
    public NavPath2D Path =>
        NavigationGuards.ReadPath<Vec2, NavPath2D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav_agent2d_get_path(Entity, ptr, cap, count, complete, totalLen),
            NavPath2D.Empty,
            NavigationWorld2D.ToPath2D,
            "NavMeshAgent2D path read failed",
            nameof(Path)
        );

    public bool SetDestination(Vector2 target)
    {
        NavigationGuards.RequireFinite(target, nameof(target));
        var ffi = new Vec2 { X = target.X, Y = target.Y };
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_agent2d_set_destination(Entity, ffi),
            nameof(SetDestination)
        );
    }

    public void ResetPath() =>
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_reset_path(Entity),
            "NavMeshAgent2D path reset failed"
        );

    public void Warp(Vector2 position)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        var ffi = new Vec2 { X = position.X, Y = position.Y };
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_warp(Entity, ffi),
            "NavMeshAgent2D warp failed"
        );
    }

    public void MoveBy(Vector2 offset)
    {
        NavigationGuards.RequireFinite(offset, nameof(offset));
        var ffi = new Vec2 { X = offset.X, Y = offset.Y };
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_move_by(Entity, ffi),
            "NavMeshAgent2D move failed"
        );
    }
}
