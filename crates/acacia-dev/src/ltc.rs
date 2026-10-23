//! `just ltc-table`: fits the linearly transformed cosine table the PBR
//! shaders shade rect and disc lights with (Heitz et al. 2016, "Real-time
//! polygonal-light shading with linearly transformed cosines") and writes it
//! to [`TABLE_PATH`].
//!
//! The file holds two layers of 64 x 64 RGBA half floats, little endian,
//! layer 0 first and each one row by row. Row t is the view angle, with
//! sqrt(1 - NoV) = t / 63, and column a the perceptual roughness a / 63:
//!
//! - layer 0: M^-1 / M^-1[1][1], its elements (0,0), (0,2), (2,0), (2,2);
//! - layer 1: the GGX directional albedo, its Schlick Fresnel part (the
//!   integral of f cos (1 - VoH)^5), 0, and the horizon-clipped form factor of
//!   a sphere cap over its unclipped one, with column z = 2 a / 63 - 1 the
//!   cosine of the cap's centre to the normal and row t / 63 its form factor.
//!
//! The fitter uses only `+ - * /` and `sqrt` in f64, and each thread fits rows
//! no other thread reads, so every platform writes the same bytes.

mod ggx;
mod lobe;
mod math;
mod nelder_mead;
mod sphere;
mod table;

use std::time::Instant;

use sha2::{Digest as _, Sha256};

use self::table::{Table, SIZE};

pub(crate) const TABLE_PATH: &str = "crates/acacia-material/data/ltc_ggx.bin";
const TEXELS: usize = SIZE * SIZE;
const TEXEL_BYTES: usize = 8;

/// Entries the fit error is reported over: columns from `min_column`, rows up
/// to `max_row`.
struct Region {
    name: &'static str,
    min_column: usize,
    max_row: usize,
}

/// The PBR shaders clamp perceptual roughness to 0.04, which samples between
/// columns 2 and 3, so columns 0 and 1 are never read. Row 54 is the last with
/// NoV >= 0.25 and row 44 the last with NoV >= 0.5.
const REGIONS: [Region; 4] = [
    Region {
        name: "every entry",
        min_column: 0,
        max_row: SIZE - 1,
    },
    Region {
        name: "roughness >= 2/63",
        min_column: 2,
        max_row: SIZE - 1,
    },
    Region {
        name: "roughness >= 2/63, NoV >= 0.25",
        min_column: 2,
        max_row: 54,
    },
    Region {
        name: "roughness >= 2/63, NoV >= 0.5",
        min_column: 2,
        max_row: 44,
    },
];

pub(crate) fn ltc_table(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just ltc-table".to_string());
    }
    let start = Instant::now();
    let table = table::fit_table();
    let seconds = start.elapsed().as_secs_f64();
    let bytes = encode(&table);
    let path = crate::workspace_root()?.join(TABLE_PATH);
    std::fs::write(&path, &bytes).map_err(|err| format!("write {}: {err}", path.display()))?;
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let digest = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    println!("fitted {TEXELS} entries in {seconds:.1} s");
    println!("wrote {TABLE_PATH}, {} bytes, sha256 {digest}", bytes.len());
    println!("fit error, total variation distance of the half-float LTC from the GGX lobe:");
    let variation = variation(&bytes);
    for region in &REGIONS {
        let values = (0..TEXELS)
            .filter(|index| index % SIZE >= region.min_column && index / SIZE <= region.max_row)
            .map(|index| variation[index])
            .collect::<Vec<_>>();
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let max = values.iter().copied().fold(0.0, f64::max);
        println!("  {}: mean {mean:.4}, max {max:.4}", region.name);
    }
    Ok(())
}

fn encode(table: &Table) -> Vec<u8> {
    let layer0 = table.entries.iter().map(|entry| entry.inverse);
    let layer1 = table
        .entries
        .iter()
        .zip(&table.sphere)
        .map(|(entry, sphere)| [entry.norm, entry.fresnel, 0.0, *sphere]);
    layer0
        .chain(layer1)
        .flat_map(texel_bytes)
        .collect::<Vec<_>>()
}

fn texel_bytes(texel: [f64; 4]) -> [u8; TEXEL_BYTES] {
    let mut bytes = [0; TEXEL_BYTES];
    for (pair, value) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(texel) {
        *pair = half::f16::from_f64(value).to_le_bytes();
    }
    bytes
}

/// Texel `index` (row * 64 + column) of `layer`, decoded.
fn texel(bytes: &[u8], layer: usize, index: usize) -> [f64; 4] {
    let offset = (layer * TEXELS + index) * TEXEL_BYTES;
    std::array::from_fn(|channel| {
        let at = offset + 2 * channel;
        half::f16::from_le_bytes([bytes[at], bytes[at + 1]]).to_f64()
    })
}

/// The fit error of every entry of the encoded table, `[t * 64 + a]`.
fn variation(bytes: &[u8]) -> Vec<f64> {
    (0..TEXELS)
        .map(|index| {
            let [norm, ..] = texel(bytes, 1, index);
            table::variation(index % SIZE, index / SIZE, texel(bytes, 0, index), norm)
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/ltc/mod.rs"]
mod tests;
