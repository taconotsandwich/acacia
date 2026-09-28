#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Path-following agent driven by the navigation runtime. Set
/// <see cref="SetDestination"/> to begin pathing, then read
/// <see cref="Velocity"/>, <see cref="HasPath"/>, and
/// <see cref="HasReachedDestination"/> to drive animation and gameplay.
/// </summary>
public sealed partial class NavMeshAgent3D : Component3D
{
    private static readonly System.Text.Encoding StrictUtf8 = new System.Text.UTF8Encoding(false, true);

    private int _agentTypeId;
    private float _speed = 3.5f;
    private float _angularSpeed = 120.0f;
    private float _acceleration = 8.0f;
    private float _stoppingDistance = 0.1f;
    private float _radius = 0.5f;
    private int _avoidancePriority = 50;

    internal NavMeshAgent3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    // -- Configuration (cached on the managed side; written through world
    //    serialization at load time and via the editor inspector). --

    /// <summary>Agent type used for pathfinding (selects which baked navmesh to use).</summary>
    public int AgentTypeId
    {
        get => _agentTypeId;
        set => _agentTypeId = checked((int)NavigationGuards.RequireAgentTypeId(value, nameof(value)));
    }

    /// <summary>Movement speed in world units per second.</summary>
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

    /// <summary>Angular speed in radians per second.</summary>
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

    /// <summary>Acceleration in world units per second squared.</summary>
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

    /// <summary>Stopping distance from the destination.</summary>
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

    /// <summary>Agent radius used at runtime for RVO and debug overlays.</summary>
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

    /// <summary>Whether the agent participates in RVO local avoidance.</summary>
    public bool AvoidanceEnabled { get; set; } = true;

    /// <summary>Avoidance priority (0 = highest, 99 = lowest).</summary>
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

    /// <summary>Auto-braking: decelerate as the agent approaches the destination.</summary>
    public bool AutoBraking { get; set; } = true;

    // -- Runtime state (read-only via FFI). --

    /// <summary>The current velocity of the agent.</summary>
    [HideInInspector]
    public Vector3 Velocity
    {
        get
        {
            unsafe
            {
                Vec3 v;
                byte ok = NativeMethods.acacia_nav_agent_get_velocity(Entity.Inner, (IntPtr)(&v));
                if (NavigationGuards.ReadBoolByte(ok, nameof(Velocity)))
                {
                    var velocity = new Vector3(v.X, v.Y, v.Z);
                    NavigationGuards.RequireFinite(velocity, nameof(Velocity));
                    return velocity;
                }
                throw new InvalidOperationException(NativeErrors.Describe("NavMeshAgent3D velocity read failed"));
            }
        }
    }

    /// <summary>
    /// The desired (pre-RVO) velocity the agent would like to move at.
    /// Differs from <see cref="Velocity"/> only when RVO avoidance has
    /// nudged the actual velocity off the path-following direction.
    /// </summary>
    [HideInInspector]
    public Vector3 DesiredVelocity
    {
        get
        {
            unsafe
            {
                Vec3 v;
                byte ok = NativeMethods.acacia_nav_agent_get_desired_velocity(Entity.Inner, (IntPtr)(&v));
                if (NavigationGuards.ReadBoolByte(ok, nameof(DesiredVelocity)))
                {
                    var velocity = new Vector3(v.X, v.Y, v.Z);
                    NavigationGuards.RequireFinite(velocity, nameof(DesiredVelocity));
                    return velocity;
                }
                throw new InvalidOperationException(NativeErrors.Describe("NavMeshAgent3D desired velocity read failed"));
            }
        }
    }

    /// <summary>True when the agent has a computed path.</summary>
    [HideInInspector]
    public bool HasPath => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent_has_path(Entity.Inner),
        nameof(HasPath));

    /// <summary>
    /// True when the agent has an active destination but no computed path yet
    /// (path is being computed or awaiting an off-mesh-link traversal).
    /// </summary>
    [HideInInspector]
    public bool PathPending => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent_path_pending(Entity.Inner),
        nameof(PathPending));

    /// <summary>True when the agent is paused at an off-mesh link.</summary>
    [HideInInspector]
    public bool IsOnOffMeshLink => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent_is_on_off_mesh_link(Entity.Inner),
        nameof(IsOnOffMeshLink));

    /// <summary>
    /// The currently active off-mesh link information. Returns <c>default</c>
    /// when <see cref="IsOnOffMeshLink"/> is false. Includes the link's
    /// gameplay-defined tag (e.g. <c>"jump"</c>, <c>"ladder"</c>) so
    /// triggers can dispatch on traversal kind.
    /// </summary>
    [HideInInspector]
    public OffMeshLinkData CurrentOffMeshLink
    {
        get
        {
            unsafe
            {
                FfiOffMeshLinkData data;
                byte ok = NativeMethods.acacia_nav_agent_get_current_off_mesh_link(Entity.Inner, (IntPtr)(&data));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(CurrentOffMeshLink)))
                    return default;
                string tag = string.Empty;
                if (data.TagLen > 0)
                {
                    byte[] buf = new byte[data.TagLen];
                    fixed (byte* ptr = buf)
                    {
                        int written = NativeMethods.acacia_nav_agent_get_current_off_mesh_link_tag(
                            Entity.Inner,
                            (IntPtr)ptr,
                            (uint)buf.Length);
                        if (written < 0)
                            throw new InvalidOperationException(NativeErrors.Describe($"NavMeshAgent3D off-mesh link tag read failed (rc={written})"));
                        if (written > buf.Length)
                            throw new InvalidOperationException("NavMeshAgent3D off-mesh link tag exceeded the advertised length.");
                        if (written > 0)
                            tag = StrictUtf8.GetString(buf, 0, written);
                    }
                }
                return new OffMeshLinkData(
                    new Vector3(data.Start.X, data.Start.Y, data.Start.Z),
                    new Vector3(data.End.X, data.End.Y, data.End.Z),
                    tag,
                    NavigationGuards.ReadBoolByte(data.Bidirectional, nameof(CurrentOffMeshLink)));
            }
        }
    }

    /// <summary>True when the agent has reached its destination.</summary>
    [HideInInspector]
    public bool HasReachedDestination => NavigationGuards.ReadBoolByte(
        NativeMethods.acacia_nav_agent_has_reached(Entity.Inner),
        nameof(HasReachedDestination));

    /// <summary>The current destination of the agent.</summary>
    [HideInInspector]
    public Vector3 Destination
    {
        get
        {
            unsafe
            {
                Vec3 d;
                byte ok = NativeMethods.acacia_nav_agent_get_destination(Entity.Inner, (IntPtr)(&d));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(Destination)))
                    throw new InvalidOperationException("NavMeshAgent3D destination is not set.");
                var destination = new Vector3(d.X, d.Y, d.Z);
                NavigationGuards.RequireFinite(destination, nameof(Destination));
                return destination;
            }
        }
    }

    /// <summary>Distance from the next waypoint through the remaining path.</summary>
    [HideInInspector]
    public float RemainingDistance
    {
        get
        {
            float distance = NativeMethods.acacia_nav_agent_remaining_distance(Entity.Inner);
            NavigationGuards.RequireNonNegative(distance, nameof(RemainingDistance));
            return distance;
        }
    }

    /// <summary>The current computed path.</summary>
    [HideInInspector]
    public NavPath3D Path
    {
        get
        {
            unsafe
            {
                // Grow buffer until it fits. Cheap because agent paths are
                // usually short and the doubling cost is O(N) amortised.
                uint capacity = 64;
                while (capacity > 0)
                {
                    var ffiBuf = new Vec3[capacity];
                    uint count = 0;
                    byte isComplete = 0;
                    float totalLength = 0f;
                    int written;
                    fixed (Vec3* ptr = ffiBuf)
                    {
                        written = NativeMethods.acacia_nav_agent_get_path(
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
                            throw new InvalidOperationException("NavMeshAgent3D path capacity exceeded uint range.");
                        capacity *= 2;
                        continue;
                    }
                    if (written < 0)
                        throw new InvalidOperationException(
                            NativeErrors.Describe($"NavMeshAgent3D path read failed (rc={written})"));
                    if (count == 0)
                        return NavPath3D.Empty;

                    var waypoints = new Vector3[written];
                    for (int i = 0; i < written; i++)
                        waypoints[i] = new Vector3(ffiBuf[i].X, ffiBuf[i].Y, ffiBuf[i].Z);
                    NavigationGuards.RequireNonNegative(totalLength, nameof(Path));
                    return new NavPath3D(
                        waypoints,
                        NavigationGuards.ReadBoolByte(isComplete, nameof(Path)),
                        totalLength);
                }
                throw new InvalidOperationException("NavMeshAgent3D path capacity exceeded uint range.");
            }
        }
    }

    /// <summary>
    /// Request that the agent path to <paramref name="target"/>. Returns true
    /// when the destination changed (and therefore the path will be recomputed
    /// on the next tick).
    /// </summary>
    public bool SetDestination(Vector3 target)
    {
        NavigationGuards.RequireFinite(target, nameof(target));
        var ffi = new Vec3 { X = target.X, Y = target.Y, Z = target.Z };
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_agent_set_destination(Entity.Inner, ffi),
            nameof(SetDestination));
    }

    /// <summary>Cancel the active path. The agent will stop on the next tick.</summary>
    public void ResetPath() =>
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent_reset_path(Entity.Inner),
            "NavMeshAgent3D path reset failed");

    /// <summary>
    /// Teleport the agent to <paramref name="position"/>. The cached path is
    /// invalidated. Note: this does not move the entity's transform; use
    /// <see cref="Transform3D"/> for that.
    /// </summary>
    public void Warp(Vector3 position)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        var ffi = new Vec3 { X = position.X, Y = position.Y, Z = position.Z };
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent_warp(Entity.Inner, ffi),
            "NavMeshAgent3D warp failed");
    }

    /// <summary>
    /// Mark the active off-mesh link traversal complete. Call this after a
    /// gameplay-driven traversal (e.g. jump animation) finishes.
    /// </summary>
    public void CompleteOffMeshLink() =>
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent_complete_off_mesh_link(Entity.Inner),
            "NavMeshAgent3D off-mesh link completion failed");

    /// <summary>
    /// Move the agent by a relative offset, bypassing the active path
    /// without invalidating it. Updates the entity's local transform
    /// position so the next agent tick sees the new location. Use
    /// <see cref="Warp"/> when you want to teleport and clear the cached
    /// path.
    /// </summary>
    public void Move(Vector3 offset)
    {
        NavigationGuards.RequireFinite(offset, nameof(offset));
        var ffi = new Vec3 { X = offset.X, Y = offset.Y, Z = offset.Z };
        ThrowIfFailed(
            NativeMethods.acacia_nav_agent_move(Entity.Inner, ffi),
            "NavMeshAgent3D move failed");
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
