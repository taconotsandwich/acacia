#nullable enable

namespace Acacia.Engine.Navigation;

/// <summary>
/// Dimension-neutral navmesh surface: per-agent-type area costs and tiled
/// baking. Dimensional queries live on <c>NavMesh3D</c> (XYZ) and
/// <c>NavMesh2D</c> (XY).
/// </summary>
public static class NavMesh
{
    /// <summary>
    /// Override the traversal cost for the given navmesh area on agent type 0.
    /// </summary>
    public static void SetAreaCost(int areaIndex, float cost) => SetAreaCost(0, areaIndex, cost);

    /// <summary>Override the traversal cost for the given navmesh area on the given agent type.</summary>
    public static void SetAreaCost(int agentTypeId, int areaIndex, float cost)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        uint area = NavigationGuards.RequireAreaIndex(areaIndex, nameof(areaIndex));
        NavigationGuards.RequireAreaCost(cost, nameof(cost));
        ThrowIfFailed(
            NativeMethods.acacia_nav_set_area_cost(agent, area, cost),
            "Area cost write failed");
    }

    /// <summary>Read the current traversal cost for the given navmesh area on agent type 0.</summary>
    public static float GetAreaCost(int areaIndex) => GetAreaCost(0, areaIndex);

    /// <summary>Read the current traversal cost for the given navmesh area on the given agent type.</summary>
    public static float GetAreaCost(int agentTypeId, int areaIndex)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        uint area = NavigationGuards.RequireAreaIndex(areaIndex, nameof(areaIndex));
        float cost = NativeMethods.acacia_nav_get_area_cost(agent, area);
        NavigationGuards.RequireAreaCost(cost, nameof(GetAreaCost));
        return cost;
    }

    /// <summary>
    /// Bake a tile-aware navmesh from a <see cref="NavMeshBuilder"/> that has
    /// already been populated with surfaces / obstacles / area modifiers /
    /// off-mesh links. The resulting tiles are loaded into a fresh
    /// <see cref="TiledNavMesh"/>; the caller takes ownership and is
    /// responsible for disposing it.
    /// </summary>
    /// <param name="builder">Staged bake input. Must not be disposed.</param>
    /// <param name="settings">Bake settings; pass <see cref="DefaultBakeSettings"/> for the spec defaults.</param>
    /// <param name="tileSize">Uniform tile footprint (world units, &gt; 0).</param>
    /// <param name="agentTypeId">Agent type identifier; baked into the tile metadata.</param>
    /// <exception cref="ArgumentNullException">builder is null.</exception>
    /// <exception cref="ArgumentOutOfRangeException">tileSize is not strictly positive.</exception>
    /// <exception cref="InvalidOperationException">The native bake call failed.</exception>
    public static TiledNavMesh BakeTiled(
        NavMeshBuilder builder,
        FfiNavMeshBakeSettings settings,
        float tileSize,
        uint agentTypeId = 0u)
    {
        if (builder is null) throw new ArgumentNullException(nameof(builder));
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));
        NavigationGuards.RequireBakeSettings(settings, nameof(settings));

        ulong iterHandle = NativeMethods.acacia_nav_builder_bake_tiled(
            builder.Handle,
            settings,
            tileSize,
            agentTypeId);
        if (iterHandle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav_builder_bake_tiled returned 0"));

        TiledNavMesh? mesh = null;
        try
        {
            int count = NativeMethods.acacia_nav_bake_tiled_count(iterHandle);
            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"acacia_nav_bake_tiled_count returned {count}"));

            mesh = new TiledNavMesh(tileSize, agentTypeId);
            for (uint i = 0; i < (uint)count; i++)
            {
                int x = 0;
                int z = 0;
                uint byteLen = 0;
                byte ok;
                unsafe
                {
                    ok = NativeMethods.acacia_nav_bake_tiled_get_tile(
                        iterHandle,
                        i,
                        (IntPtr)(&x),
                        (IntPtr)(&z),
                        (IntPtr)(&byteLen));
                }
                if (!NavigationGuards.ReadBoolByte(ok, nameof(NativeMethods.acacia_nav_bake_tiled_get_tile)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_nav_bake_tiled_get_tile failed at index {i}"));

                var buffer = new byte[byteLen];
                int written;
                unsafe
                {
                    fixed (byte* bufPtr = buffer)
                    {
                        written = NativeMethods.acacia_nav_bake_tiled_copy_bytes(
                            iterHandle,
                            i,
                            (IntPtr)bufPtr,
                            byteLen);
                    }
                }
                if (written < 0 || (uint)written != byteLen)
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"acacia_nav_bake_tiled_copy_bytes failed at index {i} (rc={written})"));

                mesh.LoadTile(buffer);
            }

            // Reaching here transfers ownership of `mesh` to the caller.
            var result = mesh;
            mesh = null;
            return result;
        }
        finally
        {
            NativeMethods.acacia_nav_bake_tiled_destroy(iterHandle);
            mesh?.Dispose();
        }
    }

    /// <summary>
    /// Bake settings used by the navmesh pipeline. Matches the defaults in
    /// the Rust <c>NavMeshBakeSettings::default</c> implementation.
    /// </summary>
    public static FfiNavMeshBakeSettings DefaultBakeSettings => new()
    {
        CellSize = 0.3f,
        CellHeight = 0.2f,
        MinRegionArea = 8,
        MergeRegionArea = 20,
        MaxEdgeLength = 12.0f,
        MaxSimplificationError = 1.3f,
        MaxVertsPerPoly = 6,
        DetailSampleDistance = 6.0f,
        DetailSampleMaxError = 1.0f,
        TwoSidedSurfaces = 0,
    };

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
