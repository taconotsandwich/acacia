//! `acacia-terrain-import` CLI: converts source-format heightmaps,
//! splatmaps, hole masks, and detail-density maps into the binary
//! `*.terrain-tile` blob the runtime loader consumes.
//!
//! Typical invocation:
//!
//! ```sh
//! acacia-terrain-import \
//!     --heightmap height.png \
//!     --resolution 513 \
//!     --format r16unorm \
//!     --height-min -50 \
//!     --height-max 500 \
//!     --tile-world-size 256 \
//!     --splatmap splat0.png \
//!     --holes holes.png \
//!     --out tile_0_0.terrain-tile
//! ```
//!
//! Spec the design notes §9.4 documents the binary chunk format
//! (`THGT` / `TSPL` / `THOL` / `TDTL`) the produced blob conforms to.
//! All conversion logic lives in [`acacia_terrain_import`] (the
//! library half of this crate) so editor plugins and integration
//! tests share the same code path as the CLI.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use acacia_terrain::HeightmapFormat;
use acacia_terrain_import::{
    import_tile, load_image, split_master_image, ImportError, TileImportInput,
};
use clap::{Parser, ValueEnum};
use glam::UVec2;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliHeightmapFormat {
    R16Unorm,
    R32Float,
}

impl From<CliHeightmapFormat> for HeightmapFormat {
    fn from(value: CliHeightmapFormat) -> Self {
        match value {
            CliHeightmapFormat::R16Unorm => HeightmapFormat::R16Unorm,
            CliHeightmapFormat::R32Float => HeightmapFormat::R32Float,
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "acacia-terrain-import",
    version,
    about = "Convert source images into an acacia-terrain tile blob.",
    long_about = None,
)]
struct Cli {
    /// Required: greyscale heightmap source (8- or 16-bit PNG, TIFF, EXR).
    #[arg(long, value_name = "PATH")]
    heightmap: PathBuf,

    /// Required: vertices per tile edge. Must match every source image.
    #[arg(long)]
    resolution: u32,

    /// Heightmap GPU format. `r16unorm` is the spec default.
    #[arg(long, value_enum, default_value_t = CliHeightmapFormat::R16Unorm)]
    format: CliHeightmapFormat,

    /// Parent terrain height-range minimum used to bake normals.
    #[arg(long)]
    height_min: f32,

    /// Parent terrain height-range maximum used to bake normals.
    #[arg(long)]
    height_max: f32,

    /// World-space length of one tile edge used to bake normals.
    #[arg(long)]
    tile_world_size: f32,

    /// Optional absolute height for source value 0 when importing
    /// `--format r32-float`. Must be paired with `--r32-max-height`.
    #[arg(long)]
    r32_min_height: Option<f32>,

    /// Optional absolute height for source value 65535 when importing
    /// `--format r32-float`. Must be paired with `--r32-min-height`.
    #[arg(long)]
    r32_max_height: Option<f32>,

    /// Output `.terrain-tile` blob path.
    #[arg(long, value_name = "PATH")]
    out: PathBuf,

    /// Tile X coordinate in the terrain grid (default 0).
    #[arg(long, default_value_t = 0)]
    tile_x: u32,

    /// Tile Y coordinate in the terrain grid (default 0).
    #[arg(long, default_value_t = 0)]
    tile_y: u32,

    /// Optional splatmap image (RGBA8). Can be passed up to 4 times
    /// for up to 16 layers (4 channels per chunk).
    #[arg(long = "splatmap", value_name = "PATH")]
    splatmaps: Vec<PathBuf>,

    /// Optional hole-mask image (greyscale). Any pixel above
    /// `--hole-threshold` punches a hole at that vertex.
    #[arg(long = "holes", value_name = "PATH")]
    hole_mask: Option<PathBuf>,

    /// Threshold for the hole mask (default 127).
    #[arg(long, default_value_t = 127)]
    hole_threshold: u8,

    /// Optional detail-density image (greyscale 8-bit).
    #[arg(long = "detail", value_name = "PATH")]
    detail_density: Option<PathBuf>,

    /// Split mode: divide the master heightmap into `N x N` tiles
    /// (sharing edge vertices). When set, `--out` is treated as a
    /// path prefix and one `.terrain-tile` file is produced per
    /// `(x, y)` coordinate (named `{prefix}-x{X}-y{Y}.terrain-tile`).
    /// `--tile-x` and `--tile-y` are ignored in split mode. The
    /// master must be exactly `1 + N * (resolution - 1)` pixels
    /// per side.
    #[arg(long)]
    split: Option<u32>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(summary) => {
            eprintln!(
                "acacia-terrain-import: wrote {} tile{} totalling {} bytes",
                summary.tile_count,
                if summary.tile_count == 1 { "" } else { "s" },
                summary.total_bytes,
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("acacia-terrain-import: error: {err}");
            ExitCode::FAILURE
        }
    }
}

struct RunSummary {
    tile_count: u32,
    total_bytes: usize,
}

fn run(cli: Cli) -> Result<RunSummary, ImportError> {
    let heightmap = load_image(&cli.heightmap, "heightmap")?;
    let splatmaps = cli
        .splatmaps
        .iter()
        .map(|p| load_image(p, "splatmap"))
        .collect::<Result<Vec<_>, _>>()?;
    let hole_mask = cli
        .hole_mask
        .as_ref()
        .map(|p| load_image(p, "hole_mask"))
        .transpose()?;
    let detail_density = cli
        .detail_density
        .as_ref()
        .map(|p| load_image(p, "detail_density"))
        .transpose()?;
    let r32_height_range = r32_height_range(&cli)?;

    if let Some(split) = cli.split {
        // Split-mode: divide every source image into NxN sub-tiles
        // and produce one blob per (x, y). Splatmaps / holes /
        // detail-density are required to share the same master
        // resolution so the split yields matching per-tile pieces.
        let h_tiles = split_master_image(&heightmap, split, cli.resolution)?;
        let splat_tile_sets: Vec<Vec<_>> = splatmaps
            .iter()
            .map(|s| split_master_image(s, split, cli.resolution))
            .collect::<Result<Vec<_>, _>>()?;
        let hole_tiles = hole_mask
            .as_ref()
            .map(|m| split_master_image(m, split, cli.resolution))
            .transpose()?;
        let detail_tiles = detail_density
            .as_ref()
            .map(|d| split_master_image(d, split, cli.resolution))
            .transpose()?;

        let mut total_bytes = 0;
        let mut tile_count = 0u32;
        for (i, tile_height) in h_tiles.into_iter().enumerate() {
            let i = i as u32;
            let x = i % split;
            let y = i / split;
            let mut tile_splatmaps = Vec::with_capacity(splat_tile_sets.len());
            for set in &splat_tile_sets {
                tile_splatmaps.push(set[i as usize].clone());
            }
            let tile_hole = hole_tiles.as_ref().map(|set| set[i as usize].clone());
            let tile_detail = detail_tiles.as_ref().map(|set| set[i as usize].clone());
            let input = TileImportInput {
                coord: UVec2::new(x, y),
                resolution: cli.resolution,
                heightmap_format: cli.format.into(),
                height_range: (cli.height_min, cli.height_max),
                tile_world_size: cli.tile_world_size,
                r32_height_range,
                heightmap: tile_height,
                splatmaps: tile_splatmaps,
                hole_mask: tile_hole,
                hole_threshold: cli.hole_threshold,
                detail_density: tile_detail,
            };
            let bytes = import_tile(input)?;
            let out_path = split_output_path(&cli.out, x, y);
            std::fs::write(&out_path, &bytes)?;
            total_bytes += bytes.len();
            tile_count += 1;
        }
        return Ok(RunSummary {
            tile_count,
            total_bytes,
        });
    }

    let input = TileImportInput {
        coord: UVec2::new(cli.tile_x, cli.tile_y),
        resolution: cli.resolution,
        heightmap_format: cli.format.into(),
        height_range: (cli.height_min, cli.height_max),
        tile_world_size: cli.tile_world_size,
        r32_height_range,
        heightmap,
        splatmaps,
        hole_mask,
        hole_threshold: cli.hole_threshold,
        detail_density,
    };

    let bytes = import_tile(input)?;
    std::fs::write(&cli.out, &bytes)?;
    Ok(RunSummary {
        tile_count: 1,
        total_bytes: bytes.len(),
    })
}

fn r32_height_range(cli: &Cli) -> Result<Option<(f32, f32)>, ImportError> {
    acacia_terrain_import::resolve_r32_height_range(cli.r32_min_height, cli.r32_max_height)
}

/// Produce the per-tile output path for `--split` mode. Given a
/// prefix `tile.terrain-tile` and tile coords (3, 7), produces
/// `tile-x3-y7.terrain-tile`. Falls back to appending coords when
/// the prefix has no `.terrain-tile` extension.
fn split_output_path(prefix: &Path, x: u32, y: u32) -> PathBuf {
    let parent = prefix.parent().unwrap_or_else(|| Path::new("."));
    let stem = prefix
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("tile");
    let ext = prefix
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("terrain-tile");
    parent.join(format!("{stem}-x{x}-y{y}.{ext}"))
}
