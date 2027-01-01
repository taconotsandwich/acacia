#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Path-following agent driven by the navigation runtime. Set
/// <see cref="SetDestination"/> to begin pathing, then read
/// <see cref="Velocity"/>, <see cref="HasPath"/>, and
/// <see cref="HasReachedDestination"/> to drive animation and gameplay.
/// </summary>
/// <remarks>Every member throws <see cref="NavAgentException"/> when the node is gone or has no agent.</remarks>
public sealed partial class NavMeshAgent3D : Component3D
{
    internal NavMeshAgent3D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform3D = Transform3D.For(entity);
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

    /// <summary>The current velocity of the agent.</summary>
    [HideInInspector]
    public Vector3 Velocity =>
        NavigationGuards.ToVector3(
            NavigationGuards
                .ReadAgentValue<Vec3>(NativeMethods.acacia_nav_agent3d_get_velocity, Entity, nameof(Velocity))
                .GetValueOrDefault()
        );

    /// <summary>
    /// The desired (pre-RVO) velocity the agent would like to move at.
    /// Differs from <see cref="Velocity"/> only when RVO avoidance has
    /// nudged the actual velocity off the path-following direction.
    /// </summary>
    [HideInInspector]
    public Vector3 DesiredVelocity =>
        NavigationGuards.ToVector3(
            NavigationGuards
                .ReadAgentValue<Vec3>(
                    NativeMethods.acacia_nav_agent3d_get_desired_velocity,
                    Entity,
                    nameof(DesiredVelocity)
                )
                .GetValueOrDefault()
        );

    /// <summary>True when the agent has a computed path.</summary>
    [HideInInspector]
    public bool HasPath =>
        NavigationGuards.ReadAgentFlag(NativeMethods.acacia_nav_agent3d_has_path(Entity), nameof(HasPath));

    /// <summary>
    /// True when the agent has an active destination but no computed path yet
    /// (path is being computed or awaiting an off-mesh-link traversal).
    /// </summary>
    [HideInInspector]
    public bool PathPending =>
        NavigationGuards.ReadAgentFlag(NativeMethods.acacia_nav_agent3d_path_pending(Entity), nameof(PathPending));

    /// <summary>True when the agent is paused at an off-mesh link.</summary>
    [HideInInspector]
    public bool IsOnOffMeshLink =>
        NavigationGuards.ReadAgentFlag(
            NativeMethods.acacia_nav_agent3d_is_on_off_mesh_link(Entity),
            nameof(IsOnOffMeshLink)
        );

    /// <summary>
    /// The currently active off-mesh link information. Returns <c>null</c>
    /// when <see cref="IsOnOffMeshLink"/> is false. Includes the link's
    /// gameplay-defined tag (e.g. <c>"jump"</c>, <c>"ladder"</c>) so
    /// triggers can dispatch on traversal kind.
    /// </summary>
    [HideInInspector]
    public OffMeshLinkData? CurrentOffMeshLink
    {
        get
        {
            unsafe
            {
                FfiOffMeshLinkData data;
                byte ok = NativeMethods.acacia_nav_agent3d_get_current_off_mesh_link(Entity, (IntPtr)(&data));
                if (!NavigationGuards.ReadAgentFlag(ok, nameof(CurrentOffMeshLink)))
                    return null;
                string tag = string.Empty;
                if (data.TagLen > 0)
                {
                    byte[] buf = new byte[data.TagLen];
                    fixed (byte* ptr = buf)
                    {
                        int written = NativeMethods.acacia_nav_agent3d_get_current_off_mesh_link_tag(
                            Entity,
                            (IntPtr)ptr,
                            (uint)buf.Length
                        );
                        if (written < 0)
                            throw new NavAgentException(
                                NavAgentError.MissingAgent,
                                NativeErrors.Describe($"NavMeshAgent3D off-mesh link tag read failed (rc={written})")
                            );
                        if (written > buf.Length)
                            throw new InvalidOperationException(
                                "NavMeshAgent3D off-mesh link tag exceeded the advertised length."
                            );
                        if (written > 0)
                            tag = RuntimeReferenceGuards.StrictUtf8.GetString(buf, 0, written);
                    }
                }
                return new OffMeshLinkData(
                    new Vector3(data.Start.X, data.Start.Y, data.Start.Z),
                    new Vector3(data.End.X, data.End.Y, data.End.Z),
                    NavigationGuards.ReadBoolByte(data.Bidirectional, nameof(CurrentOffMeshLink)),
                    NavigationGuards.ReadArea(data.Area, nameof(CurrentOffMeshLink)),
                    data.Width,
                    tag
                );
            }
        }
    }

    /// <summary>True when the agent has reached its destination.</summary>
    [HideInInspector]
    public bool HasReachedDestination =>
        NavigationGuards.ReadAgentFlag(
            NativeMethods.acacia_nav_agent3d_has_reached(Entity),
            nameof(HasReachedDestination)
        );

    /// <summary>The current destination of the agent, or <c>null</c> when it has none.</summary>
    [HideInInspector]
    public Vector3? Destination =>
        NavigationGuards.ReadAgentValue<Vec3>(
            NativeMethods.acacia_nav_agent3d_get_destination,
            Entity,
            nameof(Destination)
        )
            is { } destination
            ? NavigationGuards.ToVector3(destination)
            : null;

    /// <summary>Navmesh generation observed when this agent's cached path was last computed.</summary>
    [HideInInspector]
    public uint PathGeneration =>
        NavigationGuards
            .ReadAgentValue<uint>(NativeMethods.acacia_nav_agent3d_get_path_generation, Entity, nameof(PathGeneration))
            .GetValueOrDefault();

    /// <summary>Tiled-navmesh generation observed when this agent's cached path was last computed.</summary>
    [HideInInspector]
    public ulong LastTiledGeneration =>
        NavigationGuards
            .ReadAgentValue<ulong>(
                NativeMethods.acacia_nav_agent3d_get_last_tiled_generation,
                Entity,
                nameof(LastTiledGeneration)
            )
            .GetValueOrDefault();

    /// <summary>Distance from the next waypoint through the remaining path.</summary>
    [HideInInspector]
    public float RemainingDistance =>
        NavigationGuards.ReadAgentDistance(
            NativeMethods.acacia_nav_agent3d_remaining_distance(Entity),
            nameof(RemainingDistance)
        );

    /// <summary>The current computed path.</summary>
    [HideInInspector]
    public NavPath3D Path =>
        NavigationGuards.ReadPath<Vec3, NavPath3D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav_agent3d_get_path(Entity, ptr, cap, count, complete, totalLen),
            NavPath3D.Empty,
            NavigationWorld3D.ToPath3D,
            "NavMeshAgent3D path read failed",
            nameof(Path),
            message => new NavAgentException(NavAgentError.MissingAgent, message)
        );

    /// <summary>
    /// Request that the agent path to <paramref name="target"/>. Returns true
    /// when the destination changed (and therefore the path will be recomputed
    /// on the next tick).
    /// </summary>
    public bool SetDestination(Vector3 target)
    {
        NavigationGuards.RequireFinite(target, nameof(target));
        return NavigationGuards.ReadAgentFlag(
            NativeMethods.acacia_nav_agent3d_set_destination(Entity, NavigationGuards.ToVec3(target)),
            nameof(SetDestination)
        );
    }

    /// <summary>Cancel the active path. The agent will stop on the next tick.</summary>
    public void ResetPath() =>
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent3d_reset_path(Entity),
            "NavMeshAgent3D path reset failed",
            NavAgentException.From
        );

    /// <summary>
    /// Teleport the agent to the walkable point nearest to <paramref name="position"/>, in world space. The node
    /// and its physics body move there without interpolation, and the agent's destination, path and speed are
    /// cleared. Returns false, and changes nothing, when the agent type has no navmesh or no walkable point is
    /// near <paramref name="position"/>.
    /// </summary>
    public bool Warp(Vector3 position)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        byte warped = 0;
        unsafe
        {
            NavigationGuards.ThrowIfFailed(
                NativeMethods.acacia_nav_agent3d_warp(Entity, NavigationGuards.ToVec3(position), (IntPtr)(&warped)),
                "NavMeshAgent3D warp failed",
                NavAgentException.From
            );
        }
        return warped != 0;
    }

    /// <summary>
    /// Mark the active off-mesh link traversal complete. Call this after a
    /// gameplay-driven traversal (e.g. jump animation) finishes.
    /// </summary>
    public void CompleteOffMeshLink() =>
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent3d_complete_off_mesh_link(Entity),
            "NavMeshAgent3D off-mesh link completion failed",
            NavAgentException.From
        );

    /// <summary>
    /// Move the agent by a relative offset, bypassing the active path
    /// without invalidating it. Updates the entity's local transform
    /// position so the next agent tick sees the new location. Use
    /// <see cref="Warp"/> when you want to teleport and clear the cached
    /// path.
    /// </summary>
    public void MoveBy(Vector3 offset)
    {
        NavigationGuards.RequireFinite(offset, nameof(offset));
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent3d_move_by(Entity, NavigationGuards.ToVec3(offset)),
            "NavMeshAgent3D move failed",
            NavAgentException.From
        );
    }

    private unsafe FfiNavMeshAgent ReadData()
    {
        FfiNavMeshAgent data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent3d_get(Entity, (nint)(&data)),
            "NavMeshAgent3D read failed",
            NavAgentException.From
        );
        return data;
    }

    private unsafe void WriteData(in FfiNavMeshAgent data)
    {
        FfiNavMeshAgent copy = data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_agent3d_set(Entity, (nint)(&copy)),
            "NavMeshAgent3D write failed",
            NavAgentException.From
        );
    }
}
