#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Query engine over a <see cref="TiledNavMesh"/>. Mirrors Rust's
/// <c>TiledNavMeshQuery</c>.
/// </summary>
public sealed class TiledNavMeshQuery
{
    private const uint InitialPathCapacity = 64;
    private readonly TiledNavMesh _tiled;

    public TiledNavMeshQuery(TiledNavMesh tiled)
    {
        ArgumentNullException.ThrowIfNull(tiled);
        _tiled = tiled;
    }

    /// <summary>Underlying tiled navmesh queried by this instance.</summary>
    public TiledNavMesh Tiled => _tiled;

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/> across the loaded tile set. Returns
    /// <see cref="NavPath3D.Empty"/> when no path exists.
    /// </summary>
    public NavPath3D FindPath(Vector3 start, Vector3 goal)
    {
        TryFindPath(start, goal, out NavPath3D path);
        return path;
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/> across the loaded tile set. Returns
    /// <c>false</c> and writes <see cref="NavPath3D.Empty"/> into
    /// <paramref name="path"/> when no path exists.
    /// </summary>
    public bool TryFindPath(Vector3 start, Vector3 goal, out NavPath3D path)
    {
        ulong handle = _tiled.Handle;
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));

        var ffiStart = new Vec3 { X = start.X, Y = start.Y, Z = start.Z };
        var ffiGoal = new Vec3 { X = goal.X, Y = goal.Y, Z = goal.Z };
        uint capacity = InitialPathCapacity;
        unsafe
        {
            while (capacity > 0)
            {
                var buffer = new Vec3[capacity];
                uint count = 0;
                byte isComplete = 0;
                float totalLength = 0f;
                int written;
                fixed (Vec3* ptr = buffer)
                {
                    written = NativeMethods.acacia_nav3d_tiled_find_path(
                        handle,
                        ffiStart,
                        ffiGoal,
                        (IntPtr)ptr,
                        capacity,
                        (IntPtr)(&count),
                        (IntPtr)(&isComplete),
                        (IntPtr)(&totalLength));
                }
                if (written == NavigationGuards.TruncatedCode)
                {
                    capacity = NavigationGuards.GrowCapacity(capacity);
                    continue;
                }
                if (written < 0)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_nav3d_tiled_find_path failed (rc={written})"));
                }
                if (count == 0)
                {
                    path = NavPath3D.Empty;
                    return false;
                }

                var waypoints = new Vector3[written];
                for (int i = 0; i < written; i++)
                    waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
                NavigationGuards.RequireNonNegative(totalLength, nameof(TryFindPath));
                path = new NavPath3D(
                    waypoints,
                    NavigationGuards.ReadBoolByte(isComplete, nameof(TryFindPath)),
                    totalLength);
                return true;
            }
        }
        throw new InvalidOperationException("Tiled nav path capacity exceeded uint range.");
    }
}
