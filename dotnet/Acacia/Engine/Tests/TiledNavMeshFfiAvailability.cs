using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

internal static class TiledNavMeshFfiAvailability
{
    public static bool TiledIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "tiled-navmesh",
            "acacia_nav3d_tile_from_bytes",
            "acacia_nav3d_tile_destroy",
            "acacia_nav3d_tiled_create",
            "acacia_nav3d_tiled_destroy",
            "acacia_nav3d_tiled_get_tile_size",
            "acacia_nav3d_tiled_get_agent_type_id",
            "acacia_nav3d_tiled_get_generation",
            "acacia_nav3d_tiled_loaded_tile_count",
            "acacia_nav3d_tiled_loaded_tiles",
            "acacia_nav3d_tiled_is_loaded",
            "acacia_nav3d_tiled_get_tile",
            "acacia_nav3d_tiled_query_tiles_in_aabb",
            "acacia_nav3d_tiled_load_tile",
            "acacia_nav3d_tiled_unload_tile",
            "acacia_nav3d_tiled_query_create",
            "acacia_nav3d_tiled_query_destroy",
            "acacia_nav3d_tiled_query_set_area_cost",
            "acacia_nav3d_tiled_query_get_area_cost",
            "acacia_nav3d_tiled_query_find_nearest_poly",
            "acacia_nav3d_tiled_query_find_path",
            "acacia_nav3d_world_register_tiled",
            "acacia_nav3d_world_unregister_tiled",
            "acacia_nav3d_tiled_set_streaming_policy",
            "acacia_nav3d_tiled_set_streaming_policy_with_retry",
            "acacia_nav3d_tiled_set_filesystem_source",
            "acacia_nav3d_tiled_tick_streaming",
            "acacia_nav3d_tiled_bake_test_grid_tile",
            "acacia_nav3d_tiled_free_test_bytes",
            "acacia_error_get_last",
            "acacia_error_clear"
        );

    public static bool BuilderIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "navmesh.builder",
            "acacia_nav3d_builder_create",
            "acacia_nav3d_builder_destroy",
            "acacia_nav3d_builder_clear",
            "acacia_nav3d_builder_add_surface",
            "acacia_nav3d_builder_add_obstacle",
            "acacia_nav3d_builder_add_area_modifier",
            "acacia_nav3d_builder_add_off_mesh_link",
            "acacia_nav3d_builder_set_progress_callback",
            "acacia_nav3d_builder_bake",
            "acacia_nav3d_builder_bake_async",
            "acacia_nav3d_bake_handle_is_complete",
            "acacia_nav3d_bake_handle_try_take",
            "acacia_nav3d_bake_handle_destroy",
            "acacia_nav3d_builder_rebake_region",
            "acacia_nav3d_builder_bake_tiled",
            "acacia_nav3d_bake_tiled_count",
            "acacia_nav3d_bake_tiled_get_tile",
            "acacia_nav3d_bake_tiled_copy_bytes",
            "acacia_nav3d_bake_tiled_destroy",
            "acacia_nav3d_tile_from_bytes",
            "acacia_nav3d_tile_destroy",
            "acacia_nav3d_tiled_create",
            "acacia_nav3d_tiled_load_tile",
            "acacia_nav3d_tiled_destroy",
            "acacia_nav3d_tiled_query_create",
            "acacia_nav3d_tiled_query_destroy",
            "acacia_nav3d_tiled_query_find_path",
            "acacia_error_get_last",
            "acacia_error_clear"
        );

    /// <summary>
    /// Produce ATIL-encoded bytes for a 10x10 walkable grid tile at the given
    /// tile coordinate. Backed by the Rust-side
    /// <c>acacia_nav3d_tiled_bake_test_grid_tile</c> helper. Only callable when
    /// <see cref="TiledIsAvailable"/> is true.
    /// </summary>
    public static byte[] BakeGridTile(int tileX, int tileZ)
    {
        IntPtr lenStorage = Marshal.AllocHGlobal(sizeof(uint));
        try
        {
            Marshal.WriteInt32(lenStorage, 0);
            IntPtr ptr = NativeTestFixtures.acacia_nav3d_tiled_bake_test_grid_tile(tileX, tileZ, lenStorage);
            uint length = (uint)Marshal.ReadInt32(lenStorage);
            if (ptr == IntPtr.Zero || length == 0)
                throw new InvalidOperationException(
                    $"acacia_nav3d_tiled_bake_test_grid_tile failed at ({tileX},{tileZ})"
                );
            var buffer = new byte[length];
            Marshal.Copy(ptr, buffer, 0, (int)length);
            NativeTestFixtures.acacia_nav3d_tiled_free_test_bytes(ptr, length);
            return buffer;
        }
        finally
        {
            Marshal.FreeHGlobal(lenStorage);
        }
    }
}
