#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Path-following agent driven by the navigation runtime. Set
/// <see cref="SetDestination"/> to begin pathing, then read
/// <see cref="Velocity"/>, <see cref="HasPath"/>, and
/// <see cref="HasReachedDestination"/> to drive animation and gameplay.
/// </summary>
public sealed class NavMeshAgent3D : Component3D
{
    internal NavMeshAgent3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    // -- Configuration (cached on the managed side; written through scene
    //    serialization at load time and via the editor inspector). --

    /// <summary>Agent type used for pathfinding (selects which baked navmesh to use).</summary>
    public int AgentTypeId { get; set; }

    /// <summary>Movement speed in world units per second.</summary>
    [Range(0f, 50f)]
    public float Speed { get; set; } = 3.5f;

    /// <summary>Angular speed in radians per second.</summary>
    [Range(0f, 720f)]
    public float AngularSpeed { get; set; } = 120.0f;

    /// <summary>Acceleration in world units per second squared.</summary>
    [Range(0f, 100f)]
    public float Acceleration { get; set; } = 8.0f;

    /// <summary>Stopping distance from the destination.</summary>
    [Range(0f, 10f)]
    public float StoppingDistance { get; set; } = 0.1f;

    /// <summary>Agent radius used at runtime for RVO and debug overlays.</summary>
    [Range(0f, 5f)]
    public float Radius { get; set; } = 0.5f;

    /// <summary>Whether the agent participates in RVO local avoidance.</summary>
    public bool AvoidanceEnabled { get; set; } = true;

    /// <summary>Avoidance priority (0 = highest, 99 = lowest).</summary>
    [Range(0, 99)]
    public int AvoidancePriority { get; set; } = 50;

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
                if (NativeMethods.acacia_nav_agent_get_velocity(Entity.Inner, (IntPtr)(&v)) != 0)
                    return new Vector3(v.X, v.Y, v.Z);
                return Vector3.Zero;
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
                if (NativeMethods.acacia_nav_agent_get_desired_velocity(Entity.Inner, (IntPtr)(&v)) != 0)
                    return new Vector3(v.X, v.Y, v.Z);
                return Vector3.Zero;
            }
        }
    }

    /// <summary>True when the agent has a computed path.</summary>
    [HideInInspector]
    public bool HasPath => NativeMethods.acacia_nav_agent_has_path(Entity.Inner) != 0;

    /// <summary>
    /// True when the agent has an active destination but no computed path yet
    /// (path is being computed or awaiting an off-mesh-link traversal).
    /// </summary>
    [HideInInspector]
    public bool PathPending => NativeMethods.acacia_nav_agent_path_pending(Entity.Inner) != 0;

    /// <summary>True when the agent is paused at an off-mesh link.</summary>
    [HideInInspector]
    public bool IsOnOffMeshLink => NativeMethods.acacia_nav_agent_is_on_off_mesh_link(Entity.Inner) != 0;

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
                if (NativeMethods.acacia_nav_agent_get_current_off_mesh_link(Entity.Inner, (IntPtr)(&data)) == 0)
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
                        if (written > 0)
                            tag = System.Text.Encoding.UTF8.GetString(buf, 0, written);
                    }
                }
                return new OffMeshLinkData(
                    new Vector3(data.Start.X, data.Start.Y, data.Start.Z),
                    new Vector3(data.End.X, data.End.Y, data.End.Z),
                    tag,
                    data.Bidirectional != 0);
            }
        }
    }

    /// <summary>True when the agent has reached its destination.</summary>
    [HideInInspector]
    public bool HasReachedDestination => NativeMethods.acacia_nav_agent_has_reached(Entity.Inner) != 0;

    /// <summary>The current destination of the agent.</summary>
    [HideInInspector]
    public Vector3 Destination
    {
        get
        {
            unsafe
            {
                Vec3 d;
                if (NativeMethods.acacia_nav_agent_get_destination(Entity.Inner, (IntPtr)(&d)) != 0)
                    return new Vector3(d.X, d.Y, d.Z);
                return Vector3.Zero;
            }
        }
    }

    /// <summary>Distance from the next waypoint through the remaining path.</summary>
    [HideInInspector]
    public float RemainingDistance => NativeMethods.acacia_nav_agent_remaining_distance(Entity.Inner);

    /// <summary>The current computed path.</summary>
    [HideInInspector]
    public NavPath Path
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
                    if (written == NavPath.TruncatedCode)
                    {
                        if (capacity > uint.MaxValue / 2)
                            return NavPath.Empty;
                        capacity *= 2;
                        continue;
                    }
                    if (written < 0)
                        return NavPath.Empty;
                    if (count == 0)
                        return NavPath.Empty;

                    var waypoints = new Vector3[written];
                    for (int i = 0; i < written; i++)
                        waypoints[i] = new Vector3(ffiBuf[i].X, ffiBuf[i].Y, ffiBuf[i].Z);
                    return new NavPath(waypoints, isComplete != 0, totalLength);
                }
                return NavPath.Empty;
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
        var ffi = new Vec3 { X = target.X, Y = target.Y, Z = target.Z };
        return NativeMethods.acacia_nav_agent_set_destination(Entity.Inner, ffi) != 0;
    }

    /// <summary>Cancel the active path. The agent will stop on the next tick.</summary>
    public void ResetPath() => NativeMethods.acacia_nav_agent_reset_path(Entity.Inner);

    /// <summary>
    /// Teleport the agent to <paramref name="position"/>. The cached path is
    /// invalidated. Note: this does not move the entity's transform; use
    /// <see cref="Transform3D"/> for that.
    /// </summary>
    public void Warp(Vector3 position)
    {
        var ffi = new Vec3 { X = position.X, Y = position.Y, Z = position.Z };
        NativeMethods.acacia_nav_agent_warp(Entity.Inner, ffi);
    }

    /// <summary>
    /// Mark the active off-mesh link traversal complete. Call this after a
    /// gameplay-driven traversal (e.g. jump animation) finishes.
    /// </summary>
    public void CompleteOffMeshLink() => NativeMethods.acacia_nav_agent_complete_off_mesh_link(Entity.Inner);

    /// <summary>
    /// Move the agent by a relative offset, bypassing the active path
    /// without invalidating it. Updates the entity's local transform
    /// position so the next agent tick sees the new location. Use
    /// <see cref="Warp"/> when you want to teleport and clear the cached
    /// path.
    /// </summary>
    public void Move(Vector3 offset)
    {
        var ffi = new Vec3 { X = offset.X, Y = offset.Y, Z = offset.Z };
        NativeMethods.acacia_nav_agent_move(Entity.Inner, ffi);
    }
}
