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

use std::path::PathBuf;
use std::process::ExitCode;

use acacia_terrain::HeightmapFormat;
use acacia_terrain_import::{import_tile, load_image, ImportError, TileImportInput};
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(out) => {
            eprintln!("acacia-terrain-import: wrote {} bytes", out);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("acacia-terrain-import: error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<usize, ImportError> {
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

    let input = TileImportInput {
        coord: UVec2::new(cli.tile_x, cli.tile_y),
        resolution: cli.resolution,
        heightmap_format: cli.format.into(),
        heightmap,
        splatmaps,
        hole_mask,
        hole_threshold: cli.hole_threshold,
        detail_density,
    };

    let bytes = import_tile(input)?;
    std::fs::write(&cli.out, &bytes)?;
    Ok(bytes.len())
}
