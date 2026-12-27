//! Spine 4.2 `.skel` binary skeleton and animation reader.

mod attachments;
mod timelines;

use acacia_animation2d::skeleton::{
    BoneInheritMode, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D, PathPositionMode, PathRotateMode, PathSpacingMode,
    SlotBlendMode,
};

use crate::model::{
    SpineBone, SpineData, SpineEventData, SpineFormatError, SpineHeader, SpineIKConstraint, SpinePathConstraint,
    SpinePhysicsConstraint, SpineSlot, SpineTransformConstraint, validate_spine_version,
};

pub(crate) const MAX_STRING_TABLE: usize = 65_536;
pub(crate) const MAX_STRING_BYTES: usize = 1_048_576;
pub(crate) const MAX_EVENTS: usize = 4_096;
pub(crate) const MAX_ANIMATIONS: usize = 4_096;

pub(crate) struct BinaryReader<'a> {
    data: &'a [u8],
    pos: usize,
    strings: Vec<String>,
}

impl<'a> BinaryReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            strings: Vec::new(),
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub(crate) fn read_bytes(&mut self, len: usize, context: &'static str) -> Result<&'a [u8], SpineFormatError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(SpineFormatError::UnexpectedEof { context })?;
        if end > self.data.len() {
            return Err(SpineFormatError::UnexpectedEof { context });
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub(crate) fn read_u8(&mut self, context: &'static str) -> Result<u8, SpineFormatError> {
        Ok(self.read_bytes(1, context)?[0])
    }

    pub(crate) fn read_bool(&mut self, context: &'static str) -> Result<bool, SpineFormatError> {
        Ok(self.read_u8(context)? != 0)
    }

    pub(crate) fn read_i32_be(&mut self, context: &'static str) -> Result<i32, SpineFormatError> {
        let b = self.read_bytes(4, context)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub(crate) fn read_f32_be(&mut self, context: &'static str) -> Result<f32, SpineFormatError> {
        let b = self.read_bytes(4, context)?;
        let val = f32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        if !val.is_finite() {
            return Err(SpineFormatError::NonFiniteNumber { context });
        }
        Ok(val)
    }

    pub(crate) fn read_varint(
        &mut self,
        optimize_positive: bool,
        context: &'static str,
    ) -> Result<i32, SpineFormatError> {
        let mut result: u32 = 0;
        let mut shift = 0u32;
        for _ in 0..5 {
            let byte = self.read_u8(context)?;
            result |= u32::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                if optimize_positive {
                    return Ok(result as i32);
                }
                let decoded = ((result >> 1) as i32) ^ -((result & 1) as i32);
                return Ok(decoded);
            }
            shift += 7;
        }
        Err(SpineFormatError::VarintOverflow { context })
    }

    pub(crate) fn read_count(&mut self, kind: &'static str, limit: usize) -> Result<usize, SpineFormatError> {
        let raw = self.read_varint(true, kind)?;
        if raw < 0 {
            return Err(SpineFormatError::CountLimitExceeded {
                kind,
                count: usize::MAX,
                limit,
            });
        }
        let count = raw as usize;
        if count > limit {
            return Err(SpineFormatError::CountLimitExceeded { kind, count, limit });
        }
        Ok(count)
    }

    pub(crate) fn read_index(&mut self, kind: &'static str, len: usize) -> Result<usize, SpineFormatError> {
        let raw = self.read_varint(true, kind)?;
        if raw < 0 || (raw as usize) >= len {
            return Err(SpineFormatError::InvalidIndex {
                kind,
                index: raw.max(0) as usize,
                count: len,
            });
        }
        Ok(raw as usize)
    }

    pub(crate) fn read_string(&mut self, context: &'static str) -> Result<Option<String>, SpineFormatError> {
        let raw_len = self.read_varint(true, context)?;
        if raw_len <= 0 {
            return Ok(None);
        }
        if raw_len == 1 {
            return Ok(Some(String::new()));
        }
        let byte_len = (raw_len - 1) as usize;
        if byte_len > MAX_STRING_BYTES {
            return Err(SpineFormatError::CountLimitExceeded {
                kind: context,
                count: byte_len,
                limit: MAX_STRING_BYTES,
            });
        }
        let bytes = self.read_bytes(byte_len, context)?;
        let s = std::str::from_utf8(bytes).map_err(|_| SpineFormatError::InvalidUtf8 { context })?;
        Ok(Some(s.to_owned()))
    }

    pub(crate) fn read_string_ref(&mut self, context: &'static str) -> Result<Option<String>, SpineFormatError> {
        let raw = self.read_varint(true, context)?;
        if raw <= 0 {
            return Ok(None);
        }
        let idx = (raw - 1) as usize;
        let s = self.strings.get(idx).ok_or(SpineFormatError::InvalidIndex {
            kind: "string table",
            index: idx,
            count: self.strings.len(),
        })?;
        Ok(Some(s.clone()))
    }

    pub(crate) fn read_rgba(&mut self, context: &'static str) -> Result<[f32; 4], SpineFormatError> {
        let b = self.read_bytes(4, context)?;
        Ok([
            b[0] as f32 / 255.0,
            b[1] as f32 / 255.0,
            b[2] as f32 / 255.0,
            b[3] as f32 / 255.0,
        ])
    }

    pub(crate) fn read_rgb(&mut self, context: &'static str) -> Result<[f32; 3], SpineFormatError> {
        let b = self.read_bytes(3, context)?;
        Ok([b[0] as f32 / 255.0, b[1] as f32 / 255.0, b[2] as f32 / 255.0])
    }
}

/// Parses a Spine 4.2 `.skel` binary buffer into [`SpineData`].
pub fn parse_spine_skel(bytes: &[u8]) -> Result<SpineData, SpineFormatError> {
    let mut reader = BinaryReader::new(bytes);

    let low_hash = reader.read_i32_be("header.low_hash")? as u32;
    let high_hash = reader.read_i32_be("header.high_hash")? as u32;
    let spine_version = reader.read_string("header.version")?.unwrap_or_default();
    validate_spine_version(&spine_version)?;

    let x = reader.read_f32_be("header.x")?;
    let y = reader.read_f32_be("header.y")?;
    let width = reader.read_f32_be("header.width")?;
    let height = reader.read_f32_be("header.height")?;
    let reference_scale = reader.read_f32_be("header.reference_scale")?;
    let nonessential = reader.read_bool("header.nonessential")?;

    let (fps, images, audio) = if nonessential {
        let fps = reader.read_f32_be("header.fps")?;
        let images = reader.read_string("header.images")?.unwrap_or_default();
        let audio = reader.read_string("header.audio")?.unwrap_or_default();
        (fps, images, audio)
    } else {
        (30.0, String::new(), String::new())
    };

    let header = SpineHeader {
        hash: format!("{high_hash:08x}{low_hash:08x}"),
        spine_version,
        x,
        y,
        width,
        height,
        reference_scale,
        fps,
        images,
        audio,
    };

    let string_count = reader.read_count("string_table", MAX_STRING_TABLE)?;
    reader.strings = Vec::with_capacity(string_count);
    for _ in 0..string_count {
        let s = reader.read_string("string_table.entry")?.unwrap_or_default();
        reader.strings.push(s);
    }

    let bones = read_bones(&mut reader, nonessential)?;
    let slots = read_slots(&mut reader, bones.len(), nonessential)?;
    let ik_constraints = read_ik_constraints(&mut reader, bones.len())?;
    let transform_constraints = read_transform_constraints(&mut reader, bones.len())?;
    let path_constraints = read_path_constraints(&mut reader, bones.len(), slots.len())?;
    let physics_constraints = read_physics_constraints(&mut reader, bones.len())?;

    let total_constraints =
        ik_constraints.len() + transform_constraints.len() + path_constraints.len() + physics_constraints.len();
    if total_constraints > MAX_CONSTRAINTS_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "constraints",
            count: total_constraints,
            limit: MAX_CONSTRAINTS_2D,
        });
    }

    let skins = attachments::read_skins(
        &mut reader,
        bones.len(),
        slots.len(),
        ik_constraints.len(),
        transform_constraints.len(),
        path_constraints.len(),
        physics_constraints.len(),
        nonessential,
    )?;
    let events = read_events(&mut reader)?;
    let animations = timelines::read_animations(
        &mut reader,
        bones.len(),
        slots.len(),
        ik_constraints.len(),
        transform_constraints.len(),
        path_constraints.len(),
        physics_constraints.len(),
        &skins,
        &events,
    )?;

    if reader.remaining() != 0 {
        return Err(SpineFormatError::TrailingBytes {
            remaining: reader.remaining(),
        });
    }

    Ok(SpineData {
        header,
        bones,
        slots,
        ik_constraints,
        transform_constraints,
        path_constraints,
        physics_constraints,
        skins,
        events,
        animations,
    })
}

fn read_bones(reader: &mut BinaryReader<'_>, nonessential: bool) -> Result<Vec<SpineBone>, SpineFormatError> {
    let count = reader.read_count("bones", MAX_BONES_2D)?;
    let mut bones = Vec::with_capacity(count);
    for i in 0..count {
        let name = reader.read_string("bone.name")?.unwrap_or_default();
        let parent = if i == 0 {
            None
        } else {
            Some(reader.read_index("bone.parent", i)?)
        };
        let rotation = reader.read_f32_be("bone.rotation")?;
        let x = reader.read_f32_be("bone.x")?;
        let y = reader.read_f32_be("bone.y")?;
        let scale_x = reader.read_f32_be("bone.scale_x")?;
        let scale_y = reader.read_f32_be("bone.scale_y")?;
        let shear_x = reader.read_f32_be("bone.shear_x")?;
        let shear_y = reader.read_f32_be("bone.shear_y")?;
        let length = reader.read_f32_be("bone.length")?;
        let inherit = decode_inherit_mode(reader.read_u8("bone.inherit")?)?;
        let skin_required = reader.read_bool("bone.skin_required")?;
        if nonessential {
            let _ = reader.read_bytes(4, "bone.color")?;
            let _ = reader.read_string("bone.icon")?;
            let _ = reader.read_bool("bone.visible")?;
        }
        bones.push(SpineBone {
            name,
            parent,
            length,
            x,
            y,
            rotation,
            scale_x,
            scale_y,
            shear_x,
            shear_y,
            inherit,
            skin_required,
        });
    }
    Ok(bones)
}

fn read_slots(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
    nonessential: bool,
) -> Result<Vec<SpineSlot>, SpineFormatError> {
    let count = reader.read_count("slots", MAX_SLOTS_2D)?;
    let mut slots = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("slot.name")?.unwrap_or_default();
        let bone = reader.read_index("slot.bone", bone_count)?;
        let color = reader.read_rgba("slot.color")?;
        let dark_raw = reader.read_i32_be("slot.dark")?;
        let dark_color = if dark_raw == -1 {
            None
        } else {
            let r = ((dark_raw >> 16) & 0xFF) as f32 / 255.0;
            let g = ((dark_raw >> 8) & 0xFF) as f32 / 255.0;
            let b = (dark_raw & 0xFF) as f32 / 255.0;
            Some([r, g, b])
        };
        let attachment = reader.read_string_ref("slot.attachment")?;
        let blend_raw = reader.read_varint(true, "slot.blend")? as u32;
        let blend_mode = decode_blend_mode(blend_raw)?;
        if nonessential {
            let _ = reader.read_bool("slot.visible")?;
        }
        slots.push(SpineSlot {
            name,
            bone,
            color,
            dark_color,
            attachment,
            blend_mode,
        });
    }
    Ok(slots)
}

fn read_ik_constraints(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
) -> Result<Vec<SpineIKConstraint>, SpineFormatError> {
    let count = reader.read_count("ik_constraints", MAX_CONSTRAINTS_2D)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("ik.name")?.unwrap_or_default();
        let order = reader.read_varint(true, "ik.order")? as u32;
        let bcount = reader.read_count("ik.bones", bone_count.max(2))?;
        let mut bones = Vec::with_capacity(bcount);
        for _ in 0..bcount {
            bones.push(reader.read_index("ik.bone", bone_count)?);
        }
        let target = reader.read_index("ik.target", bone_count)?;
        let flags = reader.read_u8("ik.flags")?;
        let skin_required = (flags & 1) != 0;
        let bend_direction = if bcount < 2 || (flags & 2) != 0 { 1 } else { -1 };
        let compress = (flags & 4) != 0;
        let stretch = (flags & 8) != 0;
        let uniform = (flags & 16) != 0;
        let mix = if (flags & 32) != 0 {
            if (flags & 64) != 0 {
                reader.read_f32_be("ik.mix")?
            } else {
                1.0
            }
        } else {
            0.0
        };
        let softness = if (flags & 128) != 0 {
            reader.read_f32_be("ik.softness")?
        } else {
            0.0
        };
        out.push(SpineIKConstraint {
            name,
            order,
            skin_required,
            bones,
            target,
            mix,
            softness,
            bend_direction,
            compress,
            stretch,
            uniform,
        });
    }
    Ok(out)
}

fn read_transform_constraints(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
) -> Result<Vec<SpineTransformConstraint>, SpineFormatError> {
    let count = reader.read_count("transform_constraints", MAX_CONSTRAINTS_2D)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("transform.name")?.unwrap_or_default();
        let order = reader.read_varint(true, "transform.order")? as u32;
        let bcount = reader.read_count("transform.bones", bone_count)?;
        let mut bones = Vec::with_capacity(bcount);
        for _ in 0..bcount {
            bones.push(reader.read_index("transform.bone", bone_count)?);
        }
        let target = reader.read_index("transform.target", bone_count)?;
        let f1 = reader.read_u8("transform.flags1")?;
        let skin_required = (f1 & 1) != 0;
        let local = (f1 & 2) != 0;
        let relative = (f1 & 4) != 0;
        let rotation = opt_read_f32(reader, (f1 & 8) != 0, 0.0, "transform.rotation")?;
        let x = opt_read_f32(reader, (f1 & 16) != 0, 0.0, "transform.x")?;
        let y = opt_read_f32(reader, (f1 & 32) != 0, 0.0, "transform.y")?;
        let scale_x = opt_read_f32(reader, (f1 & 64) != 0, 0.0, "transform.scale_x")?;
        let scale_y = opt_read_f32(reader, (f1 & 128) != 0, 0.0, "transform.scale_y")?;

        let f2 = reader.read_u8("transform.flags2")?;
        let shear_y = opt_read_f32(reader, (f2 & 1) != 0, 0.0, "transform.shear_y")?;
        let mix_rotate = opt_read_f32(reader, (f2 & 2) != 0, 0.0, "transform.mix_rotate")?;
        let mix_x = opt_read_f32(reader, (f2 & 4) != 0, 0.0, "transform.mix_x")?;
        let mix_y = opt_read_f32(reader, (f2 & 8) != 0, 0.0, "transform.mix_y")?;
        let mix_scale_x = opt_read_f32(reader, (f2 & 16) != 0, 0.0, "transform.mix_scale_x")?;
        let mix_scale_y = opt_read_f32(reader, (f2 & 32) != 0, 0.0, "transform.mix_scale_y")?;
        let mix_shear_y = opt_read_f32(reader, (f2 & 64) != 0, 0.0, "transform.mix_shear_y")?;

        out.push(SpineTransformConstraint {
            name,
            order,
            skin_required,
            bones,
            target,
            rotation,
            x,
            y,
            scale_x,
            scale_y,
            shear_y,
            mix_rotate,
            mix_x,
            mix_y,
            mix_scale_x,
            mix_scale_y,
            mix_shear_y,
            local,
            relative,
        });
    }
    Ok(out)
}

fn read_path_constraints(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
    slot_count: usize,
) -> Result<Vec<SpinePathConstraint>, SpineFormatError> {
    let count = reader.read_count("path_constraints", MAX_CONSTRAINTS_2D)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("path.name")?.unwrap_or_default();
        let order_raw = reader.read_varint(true, "path.order")?;
        if order_raw < 0 {
            return Err(SpineFormatError::InvalidDiscriminant {
                kind: "path.order",
                value: order_raw as u32,
            });
        }
        let skin_required = reader.read_bool("path.skin_required")?;
        let bcount = reader.read_count("path.bones", bone_count)?;
        let mut bones = Vec::with_capacity(bcount);
        for _ in 0..bcount {
            bones.push(reader.read_index("path.bone", bone_count)?);
        }
        let target_slot = reader.read_index("path.target", slot_count)?;
        let flags = reader.read_u8("path.flags")?;
        let position_mode = if (flags & 1) == 0 {
            PathPositionMode::Fixed
        } else {
            PathPositionMode::Percent
        };
        let spacing_mode = match (flags >> 1) & 3 {
            0 => PathSpacingMode::Length,
            1 => PathSpacingMode::Fixed,
            2 => PathSpacingMode::Percent,
            _ => PathSpacingMode::Proportional,
        };
        let rotate_mode = match (flags >> 3) & 3 {
            0 => PathRotateMode::Tangent,
            1 => PathRotateMode::Chain,
            2 => PathRotateMode::ChainScale,
            other => {
                return Err(SpineFormatError::InvalidDiscriminant {
                    kind: "PathRotateMode",
                    value: u32::from(other),
                });
            }
        };
        let offset_rotation = opt_read_f32(reader, (flags & 128) != 0, 0.0, "path.offset_rotation")?;
        let position = reader.read_f32_be("path.position")?;
        let spacing = reader.read_f32_be("path.spacing")?;
        let mix_rotate = reader.read_f32_be("path.mix_rotate")?;
        let mix_x = reader.read_f32_be("path.mix_x")?;
        let mix_y = reader.read_f32_be("path.mix_y")?;
        out.push(SpinePathConstraint {
            name,
            order: order_raw as u32,
            skin_required,
            bones,
            target_slot,
            position_mode,
            spacing_mode,
            rotate_mode,
            offset_rotation,
            position,
            spacing,
            mix_rotate,
            mix_x,
            mix_y,
        });
    }
    Ok(out)
}

fn read_physics_constraints(
    reader: &mut BinaryReader<'_>,
    bone_count: usize,
) -> Result<Vec<SpinePhysicsConstraint>, SpineFormatError> {
    let count = reader.read_count("physics_constraints", MAX_CONSTRAINTS_2D)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("physics.name")?.unwrap_or_default();
        let order_raw = reader.read_varint(true, "physics.order")?;
        if order_raw < 0 {
            return Err(SpineFormatError::InvalidDiscriminant {
                kind: "physics.order",
                value: order_raw as u32,
            });
        }
        let bone = reader.read_index("physics.bone", bone_count)?;
        let f1 = reader.read_u8("physics.flags1")?;
        let skin_required = (f1 & 1) != 0;
        let x = opt_read_f32(reader, (f1 & 2) != 0, 0.0, "physics.x")?;
        let y = opt_read_f32(reader, (f1 & 4) != 0, 0.0, "physics.y")?;
        let rotate = opt_read_f32(reader, (f1 & 8) != 0, 0.0, "physics.rotate")?;
        let scale_x = opt_read_f32(reader, (f1 & 16) != 0, 0.0, "physics.scale_x")?;
        let shear_x = opt_read_f32(reader, (f1 & 32) != 0, 0.0, "physics.shear_x")?;
        let limit = opt_read_f32(reader, (f1 & 64) != 0, 5000.0, "physics.limit")?;
        let fps_byte = reader.read_u8("physics.fps")?.max(1);
        let step = 1.0 / f32::from(fps_byte);
        let inertia = reader.read_f32_be("physics.inertia")?;
        let strength = reader.read_f32_be("physics.strength")?;
        let damping = reader.read_f32_be("physics.damping")?;
        let mass_inverse = opt_read_f32(reader, (f1 & 128) != 0, 1.0, "physics.mass_inverse")?;
        let wind = reader.read_f32_be("physics.wind")?;
        let gravity = reader.read_f32_be("physics.gravity")?;
        let f2 = reader.read_u8("physics.flags2")?;
        if (f2 & !16) != 0 {
            return Err(SpineFormatError::UnverifiedBinaryFeature {
                feature: "physics constraint mix/global flags",
            });
        }
        let wind_global = (f2 & 16) != 0;
        out.push(SpinePhysicsConstraint {
            name,
            order: order_raw as u32,
            skin_required,
            bone,
            x,
            y,
            rotate,
            scale_x,
            shear_x,
            limit,
            step,
            inertia,
            strength,
            damping,
            mass_inverse,
            wind,
            gravity,
            mix: 1.0,
            x_global: false,
            y_global: false,
            rotate_global: false,
            scale_x_global: false,
            shear_x_global: false,
            wind_global,
            gravity_global: false,
            mix_global: false,
        });
    }
    Ok(out)
}

fn read_events(reader: &mut BinaryReader<'_>) -> Result<Vec<SpineEventData>, SpineFormatError> {
    let count = reader.read_count("events", MAX_EVENTS)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.read_string("event.name")?.unwrap_or_default();
        let int_value = reader.read_varint(false, "event.int")?;
        let float_value = reader.read_f32_be("event.float")?;
        let string_value = reader.read_string("event.string")?.unwrap_or_default();
        let audio_path = reader.read_string("event.audio")?.unwrap_or_default();
        let (volume, balance) = if audio_path.is_empty() {
            (1.0, 0.0)
        } else {
            (
                reader.read_f32_be("event.volume")?,
                reader.read_f32_be("event.balance")?,
            )
        };
        out.push(SpineEventData {
            name,
            int_value,
            float_value,
            string_value,
            audio_path,
            volume,
            balance,
        });
    }
    Ok(out)
}

pub(crate) fn opt_read_f32(
    reader: &mut BinaryReader<'_>,
    present: bool,
    default: f32,
    context: &'static str,
) -> Result<f32, SpineFormatError> {
    if present {
        reader.read_f32_be(context)
    } else {
        Ok(default)
    }
}

pub(crate) fn decode_inherit_mode(raw: u8) -> Result<BoneInheritMode, SpineFormatError> {
    match raw {
        0 => Ok(BoneInheritMode::Normal),
        1 => Ok(BoneInheritMode::OnlyTranslation),
        2 => Ok(BoneInheritMode::NoRotationOrReflection),
        3 => Ok(BoneInheritMode::NoScale),
        4 => Ok(BoneInheritMode::NoScaleOrReflection),
        other => Err(SpineFormatError::InvalidDiscriminant {
            kind: "BoneInheritMode",
            value: u32::from(other),
        }),
    }
}

fn decode_blend_mode(raw: u32) -> Result<SlotBlendMode, SpineFormatError> {
    match raw {
        0 => Ok(SlotBlendMode::Normal),
        1 => Ok(SlotBlendMode::Additive),
        2 => Ok(SlotBlendMode::Multiply),
        3 => Ok(SlotBlendMode::Screen),
        other => Err(SpineFormatError::InvalidDiscriminant {
            kind: "SlotBlendMode",
            value: other,
        }),
    }
}

#[cfg(test)]
#[path = "tests/skel/mod.rs"]
mod tests;
