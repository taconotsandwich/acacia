//! Spine 4.2 `.skel` binary skin and attachment deserialization.

use acacia_animation2d::skeleton::{
    MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D, MAX_SKIN_ENTRIES_2D, MAX_SKINS_2D,
};

use crate::model::{
    SpineAttachment, SpineFormatError, SpineSkin, SpineSkinAttachment, SpineVertexWeight, SpineVertices,
};

use super::{BinaryReader, opt_read_f32};

#[allow(clippy::too_many_arguments)]
pub(super) fn read_skins(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
    slot_count: usize,
    ik_count: usize,
    tf_count: usize,
    path_count: usize,
    phys_count: usize,
    nonessential: bool,
) -> Result<Vec<SpineSkin>, SpineFormatError> {
    let mut skins = Vec::new();
    let default_attachments = read_skin_slot_attachments(reader, bone_count, slot_count, nonessential)?;
    if !default_attachments.is_empty() {
        skins.push(SpineSkin {
            name: "default".to_owned(),
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            attachments: default_attachments,
        });
    }

    let named_count = reader.read_count("skins", MAX_SKINS_2D)?;
    for _ in 0..named_count {
        let name = reader.read_string("skin.name")?.unwrap_or_default();
        if nonessential {
            let _ = reader.read_bytes(4, "skin.color")?;
        }
        let bones = read_index_list(reader, "skin.bones", bone_count)?;
        let ik_constraints = read_index_list(reader, "skin.ik", ik_count)?;
        let transform_constraints = read_index_list(reader, "skin.transform", tf_count)?;
        let path_constraints = read_index_list(reader, "skin.path", path_count)?;
        let physics_constraints = read_index_list(reader, "skin.physics", phys_count)?;
        let attachments = read_skin_slot_attachments(reader, bone_count, slot_count, nonessential)?;
        skins.push(SpineSkin {
            name,
            bones,
            ik_constraints,
            transform_constraints,
            path_constraints,
            physics_constraints,
            attachments,
        });
    }
    Ok(skins)
}

fn read_index_list(
    reader: &mut BinaryReader<'_>,
    kind: &'static str,
    max_idx: usize,
) -> Result<Vec<usize>, SpineFormatError> {
    let count = reader.read_count(kind, max_idx)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(reader.read_index(kind, max_idx)?);
    }
    Ok(out)
}

fn read_skin_slot_attachments(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
    slot_count: usize,
    nonessential: bool,
) -> Result<Vec<SpineSkinAttachment>, SpineFormatError> {
    let num_slots = reader.read_count("skin.slots", slot_count)?;
    let mut out = Vec::new();
    for _ in 0..num_slots {
        let slot = reader.read_index("skin.slot", slot_count)?;
        let att_count = reader.read_count("skin.slot.attachments", MAX_SKIN_ENTRIES_2D)?;
        for _ in 0..att_count {
            let key = reader.read_string_ref("skin.attachment.key")?.unwrap_or_default();
            let attachment = read_attachment(reader, &key, bone_count, slot_count, nonessential)?;
            if out.len() >= MAX_SKIN_ENTRIES_2D {
                return Err(SpineFormatError::CountLimitExceeded {
                    kind: "skin entries",
                    count: out.len() + 1,
                    limit: MAX_SKIN_ENTRIES_2D,
                });
            }
            out.push(SpineSkinAttachment {
                slot,
                name: key,
                attachment,
            });
        }
    }
    Ok(out)
}

fn read_attachment(
    reader: &mut BinaryReader<'_>,
    key_name: &str,
    bone_count: usize,
    slot_count: usize,
    nonessential: bool,
) -> Result<SpineAttachment, SpineFormatError> {
    let flags = reader.read_u8("attachment.flags")?;
    let att_name = if (flags & 8) != 0 {
        reader
            .read_string_ref("attachment.name")?
            .unwrap_or_else(|| key_name.to_owned())
    } else {
        key_name.to_owned()
    };
    match flags & 7 {
        0 => read_region_attachment(reader, flags, att_name),
        1 => {
            let vcount = reader.read_count("bbox.vertex_count", MAX_ATTACHMENT_VERTICES_2D)?;
            let vertices = read_vertices(reader, vcount, (flags & 16) != 0, bone_count)?;
            if nonessential {
                let _ = reader.read_bytes(4, "bbox.color")?;
            }
            Ok(SpineAttachment::BoundingBox { vertices })
        }
        2 => read_mesh_attachment(reader, flags, att_name, bone_count, nonessential),
        3 => Err(SpineFormatError::UnverifiedBinaryFeature {
            feature: "linked mesh attachments",
        }),
        4 => Err(SpineFormatError::UnverifiedBinaryFeature {
            feature: "path attachments",
        }),
        5 => Err(SpineFormatError::UnverifiedBinaryFeature {
            feature: "point attachments",
        }),
        6 => {
            let end_slot = Some(reader.read_index("clipping.end_slot", slot_count)?);
            let vcount = reader.read_count("clipping.vertex_count", MAX_ATTACHMENT_VERTICES_2D)?;
            let vertices = read_vertices(reader, vcount, (flags & 16) != 0, bone_count)?;
            if nonessential {
                let _ = reader.read_bytes(4, "clipping.color")?;
            }
            Ok(SpineAttachment::Clipping { end_slot, vertices })
        }
        other => Err(SpineFormatError::InvalidDiscriminant {
            kind: "AttachmentType",
            value: u32::from(other),
        }),
    }
}

fn read_region_attachment(
    reader: &mut BinaryReader<'_>,
    flags: u8,
    att_name: String,
) -> Result<SpineAttachment, SpineFormatError> {
    let path = if (flags & 16) != 0 {
        reader
            .read_string_ref("region.path")?
            .unwrap_or_else(|| att_name.clone())
    } else {
        att_name
    };
    let color = if (flags & 32) != 0 {
        reader.read_rgba("region.color")?
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    if (flags & 64) != 0 {
        return Err(SpineFormatError::UnverifiedBinaryFeature {
            feature: "attachment sequences",
        });
    }
    let rotation = opt_read_f32(reader, (flags & 128) != 0, 0.0, "region.rotation")?;
    let x = reader.read_f32_be("region.x")?;
    let y = reader.read_f32_be("region.y")?;
    let scale_x = reader.read_f32_be("region.scale_x")?;
    let scale_y = reader.read_f32_be("region.scale_y")?;
    let width = reader.read_f32_be("region.width")?;
    let height = reader.read_f32_be("region.height")?;
    Ok(SpineAttachment::Region {
        path,
        x,
        y,
        scale_x,
        scale_y,
        rotation,
        width,
        height,
        color,
        sequence: None,
    })
}

fn read_mesh_attachment(
    reader: &mut BinaryReader<'_>,
    flags: u8,
    att_name: String,
    bone_count: usize,
    nonessential: bool,
) -> Result<SpineAttachment, SpineFormatError> {
    let path = if (flags & 16) != 0 {
        reader.read_string_ref("mesh.path")?.unwrap_or_else(|| att_name.clone())
    } else {
        att_name
    };
    let color = if (flags & 32) != 0 {
        reader.read_rgba("mesh.color")?
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    if (flags & 64) != 0 {
        return Err(SpineFormatError::UnverifiedBinaryFeature {
            feature: "attachment sequences",
        });
    }
    let hull_raw = reader.read_count("mesh.hull", MAX_ATTACHMENT_VERTICES_2D)?;
    let vcount = reader.read_count("mesh.vertex_count", MAX_ATTACHMENT_VERTICES_2D)?;
    if hull_raw > vcount || vcount * 2 < hull_raw + 2 {
        return Err(SpineFormatError::InvalidGeometry {
            context: "mesh.hull",
            detail: format!("invalid mesh hull {hull_raw} for vertex count {vcount}"),
        });
    }
    let hull_length = hull_raw as u16;
    let tri_index_count = (vcount * 2 - hull_raw - 2) * 3;
    if tri_index_count > MAX_ATTACHMENT_INDICES_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "mesh.triangles",
            count: tri_index_count,
            limit: MAX_ATTACHMENT_INDICES_2D,
        });
    }
    let vertices = read_vertices(reader, vcount, (flags & 128) != 0, bone_count)?;
    let mut uvs = Vec::with_capacity(vcount);
    for _ in 0..vcount {
        let u = reader.read_f32_be("mesh.u")?;
        let v = reader.read_f32_be("mesh.v")?;
        uvs.push([u, v]);
    }
    let mut triangles = Vec::with_capacity(tri_index_count);
    for _ in 0..tri_index_count {
        let idx = reader.read_varint(true, "mesh.tri_idx")?;
        if idx < 0 || (idx as usize) >= vcount {
            return Err(SpineFormatError::InvalidIndex {
                kind: "mesh triangle vertex",
                index: idx.max(0) as usize,
                count: vcount,
            });
        }
        triangles.push(idx as u16);
    }
    if nonessential {
        let edge_count = reader.read_count("mesh.edges", MAX_ATTACHMENT_INDICES_2D)?;
        for _ in 0..edge_count {
            let _ = reader.read_varint(true, "mesh.edge")?;
        }
        let _ = reader.read_f32_be("mesh.width")?;
        let _ = reader.read_f32_be("mesh.height")?;
    }
    Ok(SpineAttachment::Mesh {
        path,
        uvs,
        vertices,
        triangles,
        hull_length,
        color,
        sequence: None,
    })
}

fn read_vertices(
    reader: &mut BinaryReader<'_>,
    vcount: usize,
    weighted: bool,
    bone_count: usize,
) -> Result<SpineVertices, SpineFormatError> {
    if !weighted {
        let mut pts = Vec::with_capacity(vcount);
        for _ in 0..vcount {
            let x = reader.read_f32_be("vertex.x")?;
            let y = reader.read_f32_be("vertex.y")?;
            pts.push([x, y]);
        }
        return Ok(SpineVertices::Unweighted(pts));
    }
    let mut verts = Vec::with_capacity(vcount);
    for _ in 0..vcount {
        let inf_count = reader.read_count("vertex.bone_count", 255)?;
        let mut list = Vec::with_capacity(inf_count);
        for _ in 0..inf_count {
            let bone = reader.read_index("vertex.bone", bone_count)?;
            let x = reader.read_f32_be("vertex.bind_x")?;
            let y = reader.read_f32_be("vertex.bind_y")?;
            let weight = reader.read_f32_be("vertex.weight")?;
            list.push(SpineVertexWeight { bone, x, y, weight });
        }
        verts.push(list);
    }
    Ok(SpineVertices::Weighted(verts))
}
