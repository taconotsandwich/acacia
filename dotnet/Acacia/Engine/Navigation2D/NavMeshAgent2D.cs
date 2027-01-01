#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>2D path-following agent driven by the navigation runtime.</summary>
/// <remarks>Every member throws <see cref="NavAgentException"/> when the node is gone or has no agent.</remarks>
public sealed partial class NavMeshAgent2D : Component2D
{
    internal NavMeshAgent2D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform2D = Transform2D.For(entity);
    }

    /// <summary>Agent type used for pathfinding (selects which baked navmesh to use).</summary>
    public NavAgentTypeId AgentTypeId
    {
        get => new(ReadData().AgentTypeId);
        set
        {
            FfiNavMeshAgent data = ReadData();
            data.AgentTypeId = value.Value;
            WriteData(in data);
        }
    }

    /// <summary>Movement speed in world units per second.</summary>
    [Range(0f, 50f)]
    public float Speed
    {
        get => ReadData().Speed;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            FfiNavMeshAgent data = ReadData();
            data.Speed = value;
            WriteData(in data);
        }
    }

    /// <summary>Angular speed in radians per second; 120 degrees per second by default.</summary>
    [Range(0f, 720f * AcaciaMath.Deg2Rad)]
    public float AngularSpeed
    {
        get => ReadData().AngularSpeed;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            FfiNavMeshAgent data = ReadData();
            data.AngularSpeed = value;
            WriteData(in data);
        }
    }

    /// <summary>Acceleration in world units per second squared.</summary>
    [Range(0f, 100f)]
    public float Acceleration
    {
        get => ReadData().Acceleration;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            FfiNavMeshAgent data = ReadData();
            data.Acceleration = value;
            WriteData(in data);
        }
    }

    /// <summary>Stopping distance from the destination.</summary>
    [Range(0f, 10f)]
    public float StoppingDistance
    {
        get => ReadData().StoppingDistance;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            FfiNavMeshAgent data = ReadData();
            data.StoppingDistance = value;
            WriteData(in data);
        }
    }

    /// <summary>Agent radius used at runtime for RVO and debug overlays.</summary>
    [Range(0f, 5f)]
    public float Radius
    {
        get => ReadData().Radius;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            FfiNavMeshAgent data = ReadData();
            data.Radius = value;
            WriteData(in data);
        }
    }

    /// <summary>Whether the agent participates in RVO local avoidance.</summary>
    public bool AvoidanceEnabled
    {
        get => ReadData().AvoidanceEnabled != 0;
        set
        {
            FfiNavMeshAgent data = ReadData();
            data.AvoidanceEnabled = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>Avoidance priority (0 = highest, 99 = lowest).</summary>
    [Range(0, 99)]
    public int AvoidancePriority
    {
        get => ReadData().AvoidancePriority;
        set
        {
            if (value is < 0 or > 99)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "Avoidance priority must be between 0 and 99."
                );
            FfiNavMeshAgent data = ReadData();
            data.AvoidancePriority = (byte)value;
            WriteData(in data);
        }
    }

    /// <summary>Auto-braking: decelerate as the agent approaches the destination.</summary>
    public bool AutoBraking
    {
        get => ReadData().AutoBraking != 0;
        set
        {
            FfiNavMeshAgent data = ReadData();
            data.AutoBraking = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    [HideInInspector]
    public Vector2 Velocity =>
        NavigationGuards.ToVector2(
            NavigationGuards
                .ReadAgentValue<Vec2>(NativeMethods.acacia_nav_agent2d_get_velocity, Entity, nameof(Velocity))
                .GetValueOrDefault()
        );

    [HideInInspector]
    public Vector2 DesiredVelocity =>
        NavigationGuards.ToVector2(
            NavigationGuards
                .ReadAgentValue<Vec2>(
                    NativeMethods.acacia_nav_agent2d_get_desired_velocity,
                    Entity,
                    nameof(DesiredVelocity)
                )
                .GetValueOrDefault()
        );

    [HideInInspector]
    public bool HasPath =>
        NavigationGuards.ReadAgentFlag(NativeMethods.acacia_nav_agent2d_has_path(Entity), nameof(HasPath));

    [HideInInspector]
    public bool PathPending =>
        NavigationGuards.ReadAgentFlag(NativeMethods.acacia_nav_agent2d_path_pending(Entity), nameof(PathPending));

    [HideInInspector]
    public bool HasReachedDestination =>
        NavigationGuards.ReadAgentFlag(
            NativeMethods.acacia_nav_agent2d_has_reached(Entity),
            nameof(HasReachedDestination)
        );

    /// <summary>The current destination of the agent, or <c>null</c> when it has none.</summary>
    [HideInInspector]
    public Vector2? Destination =>
        NavigationGuards.ReadAgentValue<Vec2>(
            NativeMethods.acacia_nav_agent2d_get_destination,
            Entity,
            nameof(Destination)
        )
            is { } destination
            ? NavigationGuards.ToVector2(destination)
            : null;

    [HideInInspector]
    public uint PathGeneration =>
        NavigationGuards
            .ReadAgentValue<uint>(NativeMethods.acacia_nav_agent2d_get_path_generation, Entity, nameof(PathGeneration))
            .GetValueOrDefault();

    [HideInInspector]
    public float RemainingDistance =>
        NavigationGuards.ReadAgentDistance(
            NativeMethods.acacia_nav_agent2d_remaining_distance(Entity),
            nameof(RemainingDistance)
        );

    [HideInInspector]
    public NavPath2D Path =>
        NavigationGuards.ReadPath<Vec2, NavPath2D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav_agent2d_get_path(Entity, ptr, cap, count, complete, totalLen),
            NavPath2D.Empty,
            NavigationWorld2D.ToPath2D,
            "NavMeshAgent2D path read failed",
            nameof(Path),
            message => new NavAgentException(NavAgentError.MissingAgent, message)
        );

    public bool SetDestination(Vector2 target)
    {
        NavigationGuards.RequireFinite(target, nameof(target));
        return NavigationGuards.ReadAgentFlag(
            NativeMethods.acacia_nav_agent2d_set_destination(Entity, NavigationGuards.ToVec2(target)),
            nameof(SetDestination)
        );
    }

    public void ResetPath() =>
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_reset_path(Entity),
            "NavMeshAgent2D path reset failed",
            NavAgentException.From
        );

    /// <summary>
    /// Teleport the agent to the walkable point nearest to <paramref name="position"/>, in world space. The node
    /// and its physics body move there without interpolation, and the agent's destination, path and speed are
    /// cleared. Returns false, and changes nothing, when the agent type has no navmesh or no walkable point is
    /// near <paramref name="position"/>.
    /// </summary>
    public bool Warp(Vector2 position)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        byte warped = 0;
        unsafe
        {
            NavigationGuards.ThrowIfFailed(
                NativeMethods.acacia_nav_agent2d_warp(Entity, NavigationGuards.ToVec2(position), (IntPtr)(&warped)),
                "NavMeshAgent2D warp failed",
                NavAgentException.From
            );
        }
        return warped != 0;
    }

    public void MoveBy(Vector2 offset)
    {
        NavigationGuards.RequireFinite(offset, nameof(offset));
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_move_by(Entity, NavigationGuards.ToVec2(offset)),
            "NavMeshAgent2D move failed",
            NavAgentException.From
        );
    }

    private unsafe FfiNavMeshAgent ReadData()
    {
        FfiNavMeshAgent data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_get(Entity, (nint)(&data)),
            "NavMeshAgent2D read failed",
            NavAgentException.From
        );
        return data;
    }

    private unsafe void WriteData(in FfiNavMeshAgent data)
    {
        FfiNavMeshAgent copy = data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent2d_set(Entity, (nint)(&copy)),
            "NavMeshAgent2D write failed",
            NavAgentException.From
        );
    }
}
