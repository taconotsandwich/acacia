//! Engine-internal helpers and validated check/apply hooks for `acacia-terrain`.

#[cfg(feature = "terrain2d")]
pub mod terrain2d {
    use acacia_core::AssetId;

    use crate::terrain2d::{
        ShapeAngleRange, ShapeCornerSprite, ShapeFill, ShapePointStyle, ShapeProfile, ShapeProfileError,
        StoredShapeProfile, Terrain2D, TerrainError,
    };

    /// Validate all settings, the spline and the point styles of `terrain`.
    pub fn validate_terrain_2d(terrain: &Terrain2D) -> Result<(), TerrainError> {
        terrain.validate_fields()
    }

    /// Validate a mutation to `current`, returning the updated validated copy.
    pub fn check_terrain_2d(
        current: &Terrain2D,
        change: impl FnOnce(&mut Terrain2D) -> Result<(), TerrainError>,
    ) -> Result<Terrain2D, TerrainError> {
        let mut updated = current.clone();
        change(&mut updated)?;
        updated.validate_fields()?;
        Ok(updated)
    }

    /// Replace `target` with a validated `Terrain2D`.
    pub fn apply_terrain_2d(target: &mut Terrain2D, validated: Terrain2D) {
        *target = validated;
    }

    /// Validate the style of one point: its height must be finite and non-negative.
    pub fn validate_shape_point_style(style: &ShapePointStyle) -> Result<(), TerrainError> {
        style.validate()
    }

    /// Construct a `ShapeProfile` from its parts.
    pub fn new_shape_profile(
        fill: ShapeFill,
        angle_ranges: Vec<ShapeAngleRange>,
        corners: Vec<ShapeCornerSprite>,
    ) -> ShapeProfile {
        ShapeProfile {
            fill,
            angle_ranges,
            corners,
        }
    }

    /// Return the fill settings of `profile`.
    pub fn shape_profile_fill(profile: &ShapeProfile) -> ShapeFill {
        profile.fill
    }

    /// Return the edge angle ranges of `profile`.
    pub fn shape_profile_angle_ranges(profile: &ShapeProfile) -> &[ShapeAngleRange] {
        &profile.angle_ranges
    }

    /// Return the corner sprites of `profile`.
    pub fn shape_profile_corners(profile: &ShapeProfile) -> &[ShapeCornerSprite] {
        &profile.corners
    }

    /// Return every asset dependency referenced by `profile`.
    pub fn shape_profile_dependencies(profile: &ShapeProfile) -> Vec<AssetId> {
        profile.dependency_ids()
    }

    /// Validate a stored profile and build its runtime representation.
    pub fn shape_profile_from_stored(stored: StoredShapeProfile) -> Result<ShapeProfile, ShapeProfileError> {
        ShapeProfile::build_from_stored(stored)
    }
}

#[cfg(feature = "terrain3d")]
pub mod terrain3d {
    use acacia_core::HeightmapFormat;
    use glam::UVec2;

    use crate::{
        MAX_BASE_RESOLUTION, MAX_CLIPMAP_LEVELS, MAX_RESOLUTION, MIN_BASE_RESOLUTION, StreamingConfig, Terrain3D,
        TerrainData, TerrainLayer, TerrainTile, TerrainTileContent, TerrainTileData, TerrainTileError, TexelRect,
        TileState, hole_mask::HoleMask, write_heights_region,
    };

    /// Smallest explicit collider resolution; `0` selects the automatic default.
    pub const MIN_COLLISION_RESOLUTION: u32 = 8;

    /// Script-editable settings snapshot for `Terrain3D`.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct TerrainSettings {
        pub clipmap_levels: u32,
        pub clipmap_base_resolution: u32,
        pub collision_resolution: u32,
        pub load_distance: f32,
        pub hysteresis_margin: f32,
        pub memory_budget_mb: u32,
        pub max_concurrent_loads: u32,
        pub mip_streaming: bool,
    }

    /// Validation error returned by [`check_set_terrain_settings`].
    #[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
    pub enum TerrainSettingsError {
        #[error("clipmap_levels must be in [1, {MAX_CLIPMAP_LEVELS}]")]
        ClipmapLevels,
        #[error("clipmap_base_resolution must be in [{MIN_BASE_RESOLUTION}, {MAX_BASE_RESOLUTION}]")]
        ClipmapBaseResolution,
        #[error("collision_resolution must be 0 or a power of two of at least {MIN_COLLISION_RESOLUTION}")]
        CollisionResolutionFormat,
        #[error("collision_resolution must not exceed the heightmap resolution {limit}")]
        CollisionResolutionLimit { limit: u32 },
        #[error("load_distance and hysteresis_margin must be finite and non-negative")]
        NegativeOrNonFiniteDistance,
        #[error("load_distance + hysteresis_margin must be finite")]
        OverflowingUnloadDistance,
        #[error("max_concurrent_loads must be at least 1")]
        ZeroConcurrentLoads,
    }

    /// Read the script-editable settings of `terrain`.
    pub fn terrain_settings(terrain: &Terrain3D) -> TerrainSettings {
        let streaming = terrain.streaming_config;
        TerrainSettings {
            clipmap_levels: terrain.clipmap_levels,
            clipmap_base_resolution: terrain.clipmap_base_resolution,
            collision_resolution: terrain.collision_resolution,
            load_distance: streaming.load_distance,
            hysteresis_margin: streaming.hysteresis_margin,
            memory_budget_mb: streaming.memory_budget_mb,
            max_concurrent_loads: streaming.max_concurrent_loads,
            mip_streaming: streaming.mip_streaming,
        }
    }

    /// Validate `settings` against `terrain` and the engine limits.
    pub fn check_set_terrain_settings(
        terrain: &Terrain3D,
        settings: TerrainSettings,
    ) -> Result<TerrainSettings, TerrainSettingsError> {
        if !(1..=MAX_CLIPMAP_LEVELS).contains(&settings.clipmap_levels) {
            return Err(TerrainSettingsError::ClipmapLevels);
        }
        if !(MIN_BASE_RESOLUTION..=MAX_BASE_RESOLUTION).contains(&settings.clipmap_base_resolution) {
            return Err(TerrainSettingsError::ClipmapBaseResolution);
        }
        let collision = settings.collision_resolution;
        if collision != 0 {
            if collision < MIN_COLLISION_RESOLUTION || !collision.is_power_of_two() {
                return Err(TerrainSettingsError::CollisionResolutionFormat);
            }
            let limit = terrain
                .terrain_data
                .get()
                .map_or(MAX_RESOLUTION, |data| data.heightmap_resolution);
            if collision > limit {
                return Err(TerrainSettingsError::CollisionResolutionLimit { limit });
            }
        }
        let (load, margin) = (settings.load_distance, settings.hysteresis_margin);
        if !load.is_finite() || load < 0.0 || !margin.is_finite() || margin < 0.0 {
            return Err(TerrainSettingsError::NegativeOrNonFiniteDistance);
        }
        if !(load + margin).is_finite() {
            return Err(TerrainSettingsError::OverflowingUnloadDistance);
        }
        if settings.max_concurrent_loads == 0 {
            return Err(TerrainSettingsError::ZeroConcurrentLoads);
        }
        Ok(settings)
    }

    /// Apply validated `settings` onto `terrain`, preserving editor-only `auto_save`.
    pub fn apply_set_terrain_settings(terrain: &mut Terrain3D, settings: TerrainSettings) {
        terrain.clipmap_levels = settings.clipmap_levels;
        terrain.clipmap_base_resolution = settings.clipmap_base_resolution;
        terrain.collision_resolution = settings.collision_resolution;
        terrain.streaming_config = StreamingConfig {
            load_distance: settings.load_distance,
            hysteresis_margin: settings.hysteresis_margin,
            memory_budget_mb: settings.memory_budget_mb,
            max_concurrent_loads: settings.max_concurrent_loads,
            mip_streaming: settings.mip_streaming,
            auto_save: terrain.streaming_config.auto_save,
        };
    }

    /// Whether `terrain` saves tile edits to disk, which only its node file sets.
    pub fn terrain_auto_save(terrain: &Terrain3D) -> bool {
        terrain.streaming_config.auto_save
    }

    /// Turn saving tile edits to disk on or off for `terrain`.
    pub fn set_terrain_auto_save(terrain: &mut Terrain3D, auto_save: bool) {
        terrain.streaming_config.auto_save = auto_save;
    }

    /// Tile content checked against its terrain, ready to fill or replace a
    /// tile with. Built only by [`check_tile_content`].
    #[derive(Debug, Clone)]
    pub struct CheckedTileContent {
        resolution: u32,
        data: TerrainTileData,
    }

    /// Check that `coord` names a cell of `terrain`'s grid.
    pub fn check_tile_coord(terrain: &Terrain3D, coord: UVec2) -> Result<(), TerrainTileError> {
        if coord.x < terrain.grid_size.x && coord.y < terrain.grid_size.y {
            Ok(())
        } else {
            Err(TerrainTileError::OutsideGrid)
        }
    }

    /// Check `content` for the cell `coord` of `terrain` and encode it the way
    /// the sculpt tools encode heights.
    pub fn check_tile_content(
        terrain: &Terrain3D,
        coord: UVec2,
        content: &TerrainTileContent<'_>,
    ) -> Result<CheckedTileContent, TerrainTileError> {
        check_tile_coord(terrain, coord)?;
        let data = terrain.terrain_data.get().ok_or(TerrainTileError::DataNotLoaded)?;
        let resolution = data.heightmap_resolution;
        let texels = (resolution as usize)
            .checked_mul(resolution as usize)
            .ok_or(TerrainTileError::ResolutionOverflow)?;
        if content.heights.len() != texels {
            return Err(TerrainTileError::HeightsLength);
        }
        if content.heights.iter().any(|height| !height.is_finite()) {
            return Err(TerrainTileError::NonFiniteHeight);
        }
        let splatmaps = if content.splats.is_empty() {
            Vec::new()
        } else if content.splats.len() == data.splatmap_blob_len() {
            vec![content.splats.to_vec()]
        } else {
            return Err(TerrainTileError::SplatsLength);
        };
        let mut hole_mask = HoleMask::new(resolution);
        if !content.holes.is_empty() {
            if content.holes.len() != texels {
                return Err(TerrainTileError::HolesLength);
            }
            for (index, _) in content.holes.iter().enumerate().filter(|(_, hole)| **hole) {
                let x = (index % resolution as usize) as u32;
                let y = (index / resolution as usize) as u32;
                let _ = hole_mask.set_hole(x, y, true);
            }
        }
        let mut heightmap = vec![0u8; data.heightmap_blob_len()];
        write_heights_region(
            &mut heightmap,
            data.heightmap_format,
            resolution,
            data.height_range,
            TexelRect::full(resolution),
            content.heights,
        );
        Ok(CheckedTileContent {
            resolution,
            data: TerrainTileData {
                coord,
                heightmap,
                heightmap_mips: Vec::new(),
                splatmaps,
                hole_mask,
                detail_density: Vec::new(),
                normal_map: Vec::new(),
            },
        })
    }

    /// Fill the empty cell `tile` with `content`, as a script-owned tile that
    /// is resident at once and that streaming never evicts.
    pub fn fill_script_tile(tile: &mut TerrainTile, content: CheckedTileContent) -> Result<(), TerrainTileError> {
        if tile.state != TileState::Unloaded {
            return Err(TerrainTileError::Occupied);
        }
        let handle = acacia_loader::Handle::<TerrainTileData>::new(acacia_core::AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(&handle, content.data);
        tile.state = TileState::Active;
        tile.tile_data = Some(handle);
        tile.dirty_region = Some(TexelRect::full(content.resolution));
        tile.pending_collider_rebuild = false;
        tile.pending_save = false;
        tile.scripted = true;
        tile.target_mip = 0;
        Ok(())
    }

    /// Replace the whole content of the resident `tile` with `content`.
    pub fn replace_tile_content(tile: &mut TerrainTile, content: CheckedTileContent) -> Result<(), TerrainTileError> {
        if !matches!(tile.state, TileState::Loaded | TileState::Active) {
            return Err(TerrainTileError::NotResident);
        }
        let handle = tile.tile_data.as_ref().ok_or(TerrainTileError::NotResident)?;
        if !acacia_loader::engine::handle_reload_with(handle, content.data) {
            return Err(TerrainTileError::ReloadRaced);
        }
        tile.mark_dirty(TexelRect::full(content.resolution));
        Ok(())
    }

    /// Return the script-created `tile` to `Unloaded`, dropping its data. The
    /// caller queues the tile's GPU slot on `TerrainGpuReleaseQueue` when the
    /// world has one.
    pub fn release_script_tile(tile: &mut TerrainTile) -> Result<(), TerrainTileError> {
        if !tile.scripted {
            return Err(TerrainTileError::NotScripted);
        }
        tile.state = TileState::Unloaded;
        tile.tile_data = None;
        tile.dirty_region = None;
        tile.pending_collider_rebuild = false;
        tile.pending_save = false;
        tile.scripted = false;
        tile.target_mip = 0;
        Ok(())
    }

    /// Field bundle used by engine crates to construct [`TerrainData`].
    #[derive(Debug, Clone)]
    pub struct TerrainDataFields {
        pub grid_size: UVec2,
        pub tile_world_size: f32,
        pub height_range: (f32, f32),
        pub heightmap_resolution: u32,
        pub splatmap_resolution: u32,
        pub layers: Vec<TerrainLayer>,
        pub heightmap_format: HeightmapFormat,
        pub collision_resolution: u32,
        pub friction: f32,
        pub restitution: f32,
        pub collision_groups_membership: u32,
        pub collision_groups_filter: u32,
        pub tile_path_prefix: String,
    }

    pub fn new_terrain_data(fields: TerrainDataFields) -> TerrainData {
        TerrainData {
            grid_size: fields.grid_size,
            tile_world_size: fields.tile_world_size,
            height_range: fields.height_range,
            heightmap_resolution: fields.heightmap_resolution,
            splatmap_resolution: fields.splatmap_resolution,
            layers: fields.layers,
            heightmap_format: fields.heightmap_format,
            collision_resolution: fields.collision_resolution,
            friction: fields.friction,
            restitution: fields.restitution,
            collision_groups_membership: fields.collision_groups_membership,
            collision_groups_filter: fields.collision_groups_filter,
            tile_path_prefix: fields.tile_path_prefix,
        }
    }

    pub fn terrain_data_grid_size(data: &TerrainData) -> UVec2 {
        data.grid_size
    }

    pub fn terrain_data_tile_world_size(data: &TerrainData) -> f32 {
        data.tile_world_size
    }

    pub fn terrain_data_height_range(data: &TerrainData) -> (f32, f32) {
        data.height_range
    }

    pub fn terrain_data_heightmap_resolution(data: &TerrainData) -> u32 {
        data.heightmap_resolution
    }

    pub fn terrain_data_splatmap_resolution(data: &TerrainData) -> u32 {
        data.splatmap_resolution
    }

    pub fn terrain_data_layers(data: &TerrainData) -> &[TerrainLayer] {
        &data.layers
    }

    pub fn terrain_data_layers_mut(data: &mut TerrainData) -> &mut Vec<TerrainLayer> {
        &mut data.layers
    }

    pub fn terrain_data_heightmap_format(data: &TerrainData) -> HeightmapFormat {
        data.heightmap_format
    }

    pub fn terrain_data_collision_resolution(data: &TerrainData) -> u32 {
        data.collision_resolution
    }

    pub fn terrain_data_friction(data: &TerrainData) -> f32 {
        data.friction
    }

    pub fn terrain_data_restitution(data: &TerrainData) -> f32 {
        data.restitution
    }

    pub fn terrain_data_tile_path_prefix(data: &TerrainData) -> &str {
        &data.tile_path_prefix
    }

    pub fn terrain_data_tile_asset_key(data: &TerrainData, coord: UVec2) -> Option<String> {
        data.tile_asset_key(coord)
    }

    pub fn terrain_data_heightmap_blob_len(data: &TerrainData) -> usize {
        data.heightmap_blob_len()
    }

    pub fn terrain_data_splatmap_blob_len(data: &TerrainData) -> usize {
        data.splatmap_blob_len()
    }

    /// Field bundle used by engine crates to construct [`TerrainTileData`].
    #[derive(Debug, Clone)]
    pub struct TerrainTileDataFields {
        pub coord: UVec2,
        pub heightmap: Vec<u8>,
        pub heightmap_mips: Vec<Vec<u8>>,
        pub splatmaps: Vec<Vec<u8>>,
        pub hole_mask: HoleMask,
        pub detail_density: Vec<u8>,
        pub normal_map: Vec<u8>,
    }

    pub fn new_terrain_tile_data(fields: TerrainTileDataFields) -> TerrainTileData {
        TerrainTileData {
            coord: fields.coord,
            heightmap: fields.heightmap,
            heightmap_mips: fields.heightmap_mips,
            splatmaps: fields.splatmaps,
            hole_mask: fields.hole_mask,
            detail_density: fields.detail_density,
            normal_map: fields.normal_map,
        }
    }

    pub fn terrain_tile_data_coord(tile: &TerrainTileData) -> UVec2 {
        tile.coord
    }

    pub fn terrain_tile_data_set_coord(tile: &mut TerrainTileData, coord: UVec2) {
        tile.coord = coord;
    }

    pub fn terrain_tile_data_heightmap(tile: &TerrainTileData) -> &[u8] {
        &tile.heightmap
    }

    pub fn terrain_tile_data_heightmap_mut(tile: &mut TerrainTileData) -> &mut Vec<u8> {
        &mut tile.heightmap
    }

    pub fn terrain_tile_data_heightmap_mips(tile: &TerrainTileData) -> &[Vec<u8>] {
        &tile.heightmap_mips
    }

    pub fn terrain_tile_data_splatmaps(tile: &TerrainTileData) -> &[Vec<u8>] {
        &tile.splatmaps
    }

    pub fn terrain_tile_data_splatmaps_mut(tile: &mut TerrainTileData) -> &mut Vec<Vec<u8>> {
        &mut tile.splatmaps
    }

    pub fn terrain_tile_data_hole_mask(tile: &TerrainTileData) -> &HoleMask {
        &tile.hole_mask
    }

    pub fn terrain_tile_data_hole_mask_mut(tile: &mut TerrainTileData) -> &mut HoleMask {
        &mut tile.hole_mask
    }

    pub fn terrain_tile_data_detail_density(tile: &TerrainTileData) -> &[u8] {
        &tile.detail_density
    }

    pub fn terrain_tile_data_normal_map(tile: &TerrainTileData) -> &[u8] {
        &tile.normal_map
    }
}
