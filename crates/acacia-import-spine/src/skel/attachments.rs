//! Spine 4.2 `.skel` binary skin and attachment deserialization.

use acacia_animation2d::skeleton::{
    MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D, MAX_SEQUENCE_FRAMES_2D, MAX_SKIN_ENTRIES_2D, MAX_SKINS_2D,
};

use crate::model::{
    MAX_SEQUENCE_DIGITS, SpineAttachment, SpineFormatError, SpineSequence, SpineSkin, SpineSkinAttachment,
    SpineVertexWeight, SpineVertices,
};

use super::{BinaryReader, opt_read_f32};

struct PendingLinkedSkin {
    skin_pos: usize,
    att_pos: usize,
    target_skin_idx: usize,
}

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
    let mut pending_linked = Vec::new();

    let default_attachments =
        read_skin_slot_attachments(reader, 0, bone_count, slot_count, nonessential, &mut pending_linked)?;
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
        let skin_pos = skins.len();
        let name = reader.read_string("skin.name")?.unwrap_or_default();
        if nonessential {
            let _ = reader.read_bytes(4, "skin.color")?;
        }
        let bones = read_index_list(reader, "skin.bones", bone_count)?;
        let ik_constraints = read_index_list(reader, "skin.ik", ik_count)?;
        let transform_constraints = read_index_list(reader, "skin.transform", tf_count)?;
        let path_constraints = read_index_list(reader, "skin.path", path_count)?;
        let physics_constraints = read_index_list(reader, "skin.physics", phys_count)?;
        let attachments = read_skin_slot_attachments(
            reader,
            skin_pos,
            bone_count,
            slot_count,
            nonessential,
            &mut pending_linked,
        )?;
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

    let total_skins = skins.len();
    for item in pending_linked {
        let target_name =
            skins
                .get(item.target_skin_idx)
                .map(|s| s.name.clone())
                .ok_or(SpineFormatError::InvalidIndex {
                    kind: "linked mesh skin",
                    index: item.target_skin_idx,
                    count: total_skins,
                })?;
        if let Some(SpineAttachment::LinkedMesh { skin, .. }) = skins
            .get_mut(item.skin_pos)
            .and_then(|s| s.attachments.get_mut(item.att_pos))
            .map(|a| &mut a.attachment)
        {
            *skin = if target_name == "default" {
                None
            } else {
                Some(target_name)
            };
        }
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
    skin_pos: usize,
    bone_count: usize,
    slot_count: usize,
    nonessential: bool,
    pending_linked: &mut Vec<PendingLinkedSkin>,
) -> Result<Vec<SpineSkinAttachment>, SpineFormatError> {
    let num_slots = reader.read_count("skin.slots", slot_count)?;
    let mut out = Vec::new();
    for _ in 0..num_slots {
        let slot = reader.read_index("skin.slot", slot_count)?;
        let att_count = reader.read_count("skin.slot.attachments", MAX_SKIN_ENTRIES_2D)?;
        for _ in 0..att_count {
            let key = reader.read_string_ref("skin.attachment.key")?.unwrap_or_default();
            let att_pos = out.len();
            let (attachment, linked_skin_idx) = read_attachment(reader, &key, bone_count, slot_count, nonessential)?;
            if out.len() >= MAX_SKIN_ENTRIES_2D {
                return Err(SpineFormatError::CountLimitExceeded {
                    kind: "skin entries",
                    count: out.len() + 1,
                    limit: MAX_SKIN_ENTRIES_2D,
                });
            }
            if let Some(target_skin_idx) = linked_skin_idx {
                pending_linked.push(PendingLinkedSkin {
                    skin_pos,
                    att_pos,
                    target_skin_idx,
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
) -> Result<(SpineAttachment, Option<usize>), SpineFormatError> {
    let flags = reader.read_u8("attachment.flags")?;
    let att_name = if (flags & 8) != 0 {
        reader
            .read_string_ref("attachment.name")?
            .unwrap_or_else(|| key_name.to_owned())
    } else {
        key_name.to_owned()
    };
    match flags & 7 {
        0 => Ok((read_region_attachment(reader, flags, att_name)?, None)),
        1 => {
            let vcount = reader.read_count("bbox.vertex_count", MAX_ATTACHMENT_VERTICES_2D)?;
            let vertices = read_vertices(reader, vcount, (flags & 16) != 0, bone_count)?;
            if nonessential {
                let _ = reader.read_bytes(4, "bbox.color")?;
            }
            Ok((SpineAttachment::BoundingBox { vertices }, None))
        }
        2 => Ok((
            read_mesh_attachment(reader, flags, att_name, bone_count, nonessential)?,
            None,
        )),
        3 => read_linked_mesh_attachment(reader, flags, att_name, nonessential),
        4 => Ok((read_path_attachment(reader, flags, bone_count, nonessential)?, None)),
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
            Ok((SpineAttachment::Clipping { end_slot, vertices }, None))
        }
        other => Err(SpineFormatError::InvalidDiscriminant {
            kind: "AttachmentType",
            value: u32::from(other),
        }),
    }
}

fn read_sequence(reader: &mut BinaryReader<'_>) -> Result<SpineSequence, SpineFormatError> {
    let count = reader.read_count("sequence.count", MAX_SEQUENCE_FRAMES_2D)? as u32;
    if count == 0 {
        return Err(SpineFormatError::InvalidGeometry {
            context: "sequence.count",
            detail: "sequence count must be > 0".to_owned(),
        });
    }
    let start_raw = reader.read_varint(true, "sequence.start")?;
    if start_raw < 0 {
        return Err(SpineFormatError::InvalidGeometry {
            context: "sequence.start",
            detail: "sequence start index must be >= 0".to_owned(),
        });
    }
    let digits = reader.read_count("sequence.digits", MAX_SEQUENCE_DIGITS as usize)? as u32;
    let setup_raw = reader.read_varint(true, "sequence.setup")?;
    if setup_raw < 0 {
        return Err(SpineFormatError::InvalidGeometry {
            context: "sequence.setup",
            detail: "sequence setup index must be >= 0".to_owned(),
        });
    }
    Ok(SpineSequence {
        count,
        start: start_raw as u32,
        digits,
        setup_index: setup_raw as u32,
    })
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
    let sequence = if (flags & 64) != 0 {
        Some(read_sequence(reader)?)
    } else {
        None
    };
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
        sequence,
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
            feature: "mesh attachment sequences",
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

fn read_linked_mesh_attachment(
    reader: &mut BinaryReader<'_>,
    flags: u8,
    att_name: String,
    nonessential: bool,
) -> Result<(SpineAttachment, Option<usize>), SpineFormatError> {
    let path = if (flags & 16) != 0 {
        reader
            .read_string_ref("linkedmesh.path")?
            .unwrap_or_else(|| att_name.clone())
    } else {
        att_name
    };
    let color = if (flags & 32) != 0 {
        reader.read_rgba("linkedmesh.color")?
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    if (flags & 64) != 0 {
        return Err(SpineFormatError::UnverifiedBinaryFeature {
            feature: "linked mesh sequences",
        });
    }
    let timelines = (flags & 128) != 0;
    let skin_raw = reader.read_varint(true, "linkedmesh.skin")?;
    if skin_raw < 0 {
        return Err(SpineFormatError::InvalidIndex {
            kind: "linked mesh skin",
            index: 0,
            count: 0,
        });
    }
    let parent = reader.read_string_ref("linkedmesh.parent")?.unwrap_or_default();
    if nonessential {
        let _ = reader.read_f32_be("linkedmesh.width")?;
        let _ = reader.read_f32_be("linkedmesh.height")?;
    }
    Ok((
        SpineAttachment::LinkedMesh {
            path,
            skin: None,
            parent,
            timelines,
            color,
            sequence: None,
        },
        Some(skin_raw as usize),
    ))
}

fn read_path_attachment(
    reader: &mut BinaryReader<'_>,
    flags: u8,
    bone_count: usize,
    nonessential: bool,
) -> Result<SpineAttachment, SpineFormatError> {
    let closed = (flags & 16) != 0;
    let constant_speed = (flags & 32) != 0;
    let weighted = (flags & 64) != 0;
    let vcount = reader.read_count("path.vertex_count", MAX_ATTACHMENT_VERTICES_2D)?;
    if vcount < 6 || !vcount.is_multiple_of(3) {
        return Err(SpineFormatError::InvalidGeometry {
            context: "path.vertex_count",
            detail: format!("path vertex count {vcount} must be a multiple of 3 and >= 6"),
        });
    }
    let vertices = read_vertices(reader, vcount, weighted, bone_count)?;
    let knot_count = vcount / 3;
    let mut lengths = Vec::with_capacity(knot_count);
    for _ in 0..knot_count {
        lengths.push(reader.read_f32_be("path.length")?);
    }
    if nonessential {
        let _ = reader.read_bytes(4, "path.color")?;
    }
    Ok(SpineAttachment::Path {
        vertices,
        lengths,
        closed,
        constant_speed,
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
