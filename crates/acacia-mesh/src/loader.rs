use acacia_loader::{AssetLoader, LoadContext};

use super::*;

/// Loads a `Mesh` from Acacia mesh binary data.
pub struct MeshLoader;

impl AssetLoader for MeshLoader {
    type Asset = Mesh;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Mesh, AssetError> {
        if bytes.len() < MESH_ENVELOPE_SIZE + 28 {
            return Err(AssetError::Deserialize("mesh data too short".into()));
        }
        if &bytes[0..4] != MESH_MAGIC {
            return Err(AssetError::Deserialize(
                "mesh data has invalid Acacia mesh magic".into(),
            ));
        }
        let lod_section = LodSection::from_byte(bytes[4])?;
        if bytes[5..8] != [0, 0, 0] {
            return Err(AssetError::Deserialize(
                "mesh envelope reserved bytes must be zero".into(),
            ));
        }

        let mut offset = MESH_ENVELOPE_SIZE;
        let mut mesh = decode_mesh_body(bytes, &mut offset)?;

        match lod_section {
            LodSection::None => {}
            LodSection::Embedded => {
                let level_count = read_u32(bytes, &mut offset)? as usize;
                let mut levels = Vec::with_capacity(level_count);
                for _ in 0..level_count {
                    let screen_threshold = read_f32(bytes, &mut offset, "truncated LOD threshold")?;
                    let level_mesh = decode_mesh_body(bytes, &mut offset)?;
                    levels.push(LodLevel {
                        mesh: level_mesh,
                        screen_threshold,
                    });
                }
                mesh.lods = levels;
            }
            LodSection::Reference => {
                let level_count = read_u32(bytes, &mut offset)? as usize;
                let mut levels = Vec::with_capacity(level_count);
                for _ in 0..level_count {
                    let screen_threshold = read_f32(bytes, &mut offset, "truncated LOD threshold")?;
                    levels.push(LodLevel {
                        mesh: empty_mesh(),
                        screen_threshold,
                    });
                }
                mesh.lods = levels;
            }
        }

        if offset != bytes.len() {
            return Err(AssetError::Deserialize(
                "mesh data contains trailing bytes".into(),
            ));
        }

        Ok(mesh)
    }

    fn extensions(&self) -> &[&str] {
        &["mesh"]
    }
}
