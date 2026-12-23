namespace Acacia.Engine.Tests;

/// <summary>
/// Detects whether the <c>acacia_ffi</c> native library is loadable from the current process.
/// The <see cref="NativeFfiFixture"/> module initialiser tries to load
/// <c>libacacia_runtime</c> from the cargo target directory and installs the
/// handle on <see cref="NativeLibraryResolver"/>. When that load succeeds the
/// probe below reports <c>true</c> and the gated tests exercise the FFI
/// end-to-end. When the dylib is missing (e.g. a fresh checkout that has not
/// run <c>cargo build</c>) the probe stays <c>false</c> and the gated tests
/// short-circuit in ordinary local runs; required-native mode fails instead.
/// </summary>
internal static class CollectionsFfiAvailability
{
    public static bool SpatialMapIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "collections.spatial-map",
            "acacia_collections_spatial_map3d_new",
            "acacia_collections_spatial_map3d_insert",
            "acacia_collections_spatial_map3d_insert_batch",
            "acacia_collections_spatial_map3d_remove",
            "acacia_collections_spatial_map3d_update",
            "acacia_collections_spatial_map3d_query_aabb",
            "acacia_collections_spatial_map3d_query_sphere",
            "acacia_collections_spatial_map3d_query_frustum",
            "acacia_collections_spatial_map3d_query_point",
            "acacia_collections_spatial_map3d_raycast",
            "acacia_collections_spatial_map3d_nearest",
            "acacia_collections_spatial_map3d_rebuild",
            "acacia_collections_spatial_map3d_clear",
            "acacia_collections_spatial_map3d_len",
            "acacia_collections_spatial_map3d_dispose",
            "acacia_collections_spatial_map2d_new",
            "acacia_collections_spatial_map2d_insert",
            "acacia_collections_spatial_map2d_insert_batch",
            "acacia_collections_spatial_map2d_remove",
            "acacia_collections_spatial_map2d_update",
            "acacia_collections_spatial_map2d_query_rect",
            "acacia_collections_spatial_map2d_query_circle",
            "acacia_collections_spatial_map2d_query_point",
            "acacia_collections_spatial_map2d_raycast",
            "acacia_collections_spatial_map2d_nearest",
            "acacia_collections_spatial_map2d_rebuild",
            "acacia_collections_spatial_map2d_clear",
            "acacia_collections_spatial_map2d_len",
            "acacia_collections_spatial_map2d_dispose"
        );

    public static bool KdTreeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "collections.kd-tree",
            "acacia_collections_kd_tree3d_build",
            "acacia_collections_kd_tree3d_nearest",
            "acacia_collections_kd_tree3d_k_nearest",
            "acacia_collections_kd_tree3d_within_radius",
            "acacia_collections_kd_tree3d_len",
            "acacia_collections_kd_tree3d_dispose",
            "acacia_collections_kd_tree2d_build",
            "acacia_collections_kd_tree2d_nearest",
            "acacia_collections_kd_tree2d_k_nearest",
            "acacia_collections_kd_tree2d_within_radius",
            "acacia_collections_kd_tree2d_len",
            "acacia_collections_kd_tree2d_dispose"
        );

    public static bool BvhTreeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "collections.bvh-tree",
            "acacia_collections_bvh_tree3d_build",
            "acacia_collections_bvh_tree3d_insert",
            "acacia_collections_bvh_tree3d_insert_batch",
            "acacia_collections_bvh_tree3d_remove",
            "acacia_collections_bvh_tree3d_update",
            "acacia_collections_bvh_tree3d_query_aabb",
            "acacia_collections_bvh_tree3d_query_sphere",
            "acacia_collections_bvh_tree3d_raycast",
            "acacia_collections_bvh_tree3d_raycast_all",
            "acacia_collections_bvh_tree3d_query_point",
            "acacia_collections_bvh_tree3d_nearest",
            "acacia_collections_bvh_tree3d_rebuild",
            "acacia_collections_bvh_tree3d_clear",
            "acacia_collections_bvh_tree3d_len",
            "acacia_collections_bvh_tree3d_dispose",
            "acacia_collections_bvh_tree2d_build",
            "acacia_collections_bvh_tree2d_insert",
            "acacia_collections_bvh_tree2d_insert_batch",
            "acacia_collections_bvh_tree2d_remove",
            "acacia_collections_bvh_tree2d_update",
            "acacia_collections_bvh_tree2d_query_rect",
            "acacia_collections_bvh_tree2d_query_circle",
            "acacia_collections_bvh_tree2d_raycast",
            "acacia_collections_bvh_tree2d_raycast_all",
            "acacia_collections_bvh_tree2d_query_point",
            "acacia_collections_bvh_tree2d_nearest",
            "acacia_collections_bvh_tree2d_rebuild",
            "acacia_collections_bvh_tree2d_clear",
            "acacia_collections_bvh_tree2d_len",
            "acacia_collections_bvh_tree2d_dispose"
        );
}
