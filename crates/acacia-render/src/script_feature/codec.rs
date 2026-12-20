use std::borrow::Cow;

use acacia_core::Color;

use crate::material::MaterialPassTag;

use super::types::{
    AcaciaRenderPasses, AcaciaRenderTarget, BlitPass, BlurPass, ClearTargetPass, DrawMaterialPass, PassCommand,
    ScriptPassError, TargetKind,
};

/// Magic bytes starting every versioned script pass buffer (`"ARPB"`).
pub const PASS_BUFFER_MAGIC: [u8; 4] = *b"ARPB";

/// Current binary format version of the per-camera script pass buffer.
pub const PASS_BUFFER_VERSION: u16 = 1;

/// Maximum byte length accepted for a single per-camera pass buffer.
pub const MAX_PASS_BUFFER_BYTES: usize = 1024 * 1024;

/// Maximum command count accepted in a single per-camera pass buffer.
pub const MAX_PASS_COMMANDS: u32 = 1024;

const MAX_STRING_BYTES: usize = 256;

const CMD_CLEAR_TARGET: u16 = 1;
const CMD_BLIT: u16 = 2;
const CMD_BLUR: u16 = 3;
const CMD_DRAW_MATERIAL_PASS: u16 = 4;

const TARGET_CAMERA_COLOR: u8 = 0;
const TARGET_CAMERA_DEPTH: u8 = 1;
const TARGET_CAMERA_LDR: u8 = 2;
const TARGET_FRAME_OUTPUT: u8 = 3;
const TARGET_NAMED: u8 = 4;

/// A validated, decoded per-camera list of declared script render passes.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptPassBuffer {
    version: u16,
    pub(crate) commands: Vec<PassCommand>,
}

impl ScriptPassBuffer {
    pub fn version(&self) -> u16 {
        self.version
    }

    pub fn command_count(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

/// Encode `passes` into the versioned binary pass buffer format.
pub fn encode_pass_buffer(passes: &AcaciaRenderPasses) -> Result<Vec<u8>, ScriptPassError> {
    let count = u32::try_from(passes.commands.len()).map_err(|_| ScriptPassError::TooManyCommands {
        count: u32::MAX,
        max: MAX_PASS_COMMANDS,
    })?;
    if count > MAX_PASS_COMMANDS {
        return Err(ScriptPassError::TooManyCommands {
            count,
            max: MAX_PASS_COMMANDS,
        });
    }

    let mut out = Vec::with_capacity(12 + passes.commands.len() * 32);
    out.extend_from_slice(&PASS_BUFFER_MAGIC);
    out.extend_from_slice(&PASS_BUFFER_VERSION.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let mut payload = Vec::new();
    for command in &passes.commands {
        payload.clear();
        let tag = match command {
            PassCommand::ClearTarget(pass) => {
                validate_target(pass.target())?;
                validate_color(pass.color())?;
                write_str(&mut payload, pass.name())?;
                write_target(&mut payload, pass.target())?;
                write_color(&mut payload, pass.color());
                payload.push(u8::from(pass.clear_depth()));
                CMD_CLEAR_TARGET
            }
            PassCommand::Blit(pass) => {
                validate_target(pass.source())?;
                validate_target(pass.destination())?;
                if pass.source() == pass.destination() {
                    return Err(ScriptPassError::SameSourceAndDestination {
                        target: pass.source().name().to_owned(),
                    });
                }
                validate_color(pass.tint())?;
                write_str(&mut payload, pass.name())?;
                write_target(&mut payload, pass.source())?;
                write_target(&mut payload, pass.destination())?;
                write_color(&mut payload, pass.tint());
                payload.push(u8::from(pass.publish_scene_color()));
                CMD_BLIT
            }
            PassCommand::Blur(pass) => {
                validate_target(pass.source())?;
                validate_target(pass.destination())?;
                if pass.source() == pass.destination() {
                    return Err(ScriptPassError::SameSourceAndDestination {
                        target: pass.source().name().to_owned(),
                    });
                }
                validate_sigma(pass.sigma())?;
                write_str(&mut payload, pass.name())?;
                write_target(&mut payload, pass.source())?;
                write_target(&mut payload, pass.destination())?;
                payload.extend_from_slice(&pass.sigma().to_le_bytes());
                payload.push(u8::from(pass.publish_scene_color()));
                CMD_BLUR
            }
            PassCommand::DrawMaterialPass(pass) => {
                validate_target(pass.destination())?;
                if let Some(depth) = pass.depth() {
                    validate_target(depth)?;
                }
                write_str(&mut payload, pass.name())?;
                write_str(&mut payload, pass.tag().name())?;
                write_target(&mut payload, pass.destination())?;
                match pass.depth() {
                    Some(depth) => {
                        payload.push(1);
                        write_target(&mut payload, depth)?;
                    }
                    None => payload.push(0),
                }
                match pass.culling_mask() {
                    Some(mask) => {
                        payload.push(1);
                        payload.extend_from_slice(&mask.to_le_bytes());
                    }
                    None => payload.push(0),
                }
                CMD_DRAW_MATERIAL_PASS
            }
        };

        let payload_len = u32::try_from(payload.len()).map_err(|_| ScriptPassError::BufferTooLarge {
            len: payload.len(),
            max: MAX_PASS_BUFFER_BYTES,
        })?;
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&payload_len.to_le_bytes());
        out.extend_from_slice(&payload);
        if out.len() > MAX_PASS_BUFFER_BYTES {
            return Err(ScriptPassError::BufferTooLarge {
                len: out.len(),
                max: MAX_PASS_BUFFER_BYTES,
            });
        }
    }

    Ok(out)
}

/// Decode and validate a versioned binary pass buffer.
pub fn decode_pass_buffer(bytes: &[u8]) -> Result<ScriptPassBuffer, ScriptPassError> {
    if bytes.len() > MAX_PASS_BUFFER_BYTES {
        return Err(ScriptPassError::BufferTooLarge {
            len: bytes.len(),
            max: MAX_PASS_BUFFER_BYTES,
        });
    }
    let mut cursor = Cursor::new(bytes);
    let magic = cursor.read_array::<4>()?;
    if magic != PASS_BUFFER_MAGIC {
        return Err(ScriptPassError::InvalidMagic);
    }
    let version = cursor.read_u16()?;
    if version != PASS_BUFFER_VERSION {
        return Err(ScriptPassError::UnsupportedVersion { version });
    }
    let flags = cursor.read_u16()?;
    if flags != 0 {
        return Err(ScriptPassError::UnsupportedFlags { flags });
    }
    let count = cursor.read_u32()?;
    if count > MAX_PASS_COMMANDS {
        return Err(ScriptPassError::TooManyCommands {
            count,
            max: MAX_PASS_COMMANDS,
        });
    }

    let mut commands = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let tag = cursor.read_u16()?;
        let payload_len = cursor.read_u32()? as usize;
        let payload = cursor.read_slice(payload_len)?;
        let mut inner = Cursor::new(payload);
        let command = match tag {
            CMD_CLEAR_TARGET => decode_clear_target(&mut inner)?,
            CMD_BLIT => decode_blit(&mut inner)?,
            CMD_BLUR => decode_blur(&mut inner)?,
            CMD_DRAW_MATERIAL_PASS => decode_draw_material_pass(&mut inner)?,
            unknown => return Err(ScriptPassError::UnknownCommand { tag: unknown }),
        };
        inner.finish()?;
        commands.push(command);
    }
    cursor.finish()?;
    Ok(ScriptPassBuffer { version, commands })
}

fn decode_clear_target(cursor: &mut Cursor<'_>) -> Result<PassCommand, ScriptPassError> {
    let name = cursor.read_string()?;
    let target = cursor.read_target()?;
    let color = cursor.read_color()?;
    let clear_depth = cursor.read_bool()?;
    Ok(PassCommand::ClearTarget(
        ClearTargetPass::new(target)
            .with_name(name)
            .with_color(color)
            .with_clear_depth(clear_depth),
    ))
}

fn decode_blit(cursor: &mut Cursor<'_>) -> Result<PassCommand, ScriptPassError> {
    let name = cursor.read_string()?;
    let source = cursor.read_target()?;
    let destination = cursor.read_target()?;
    if source == destination {
        return Err(ScriptPassError::SameSourceAndDestination {
            target: source.name().to_owned(),
        });
    }
    let tint = cursor.read_color()?;
    let publish_scene_color = cursor.read_bool()?;
    Ok(PassCommand::Blit(
        BlitPass::new(source, destination)
            .with_name(name)
            .with_tint(tint)
            .with_publish_scene_color(publish_scene_color),
    ))
}

fn decode_blur(cursor: &mut Cursor<'_>) -> Result<PassCommand, ScriptPassError> {
    let name = cursor.read_string()?;
    let source = cursor.read_target()?;
    let destination = cursor.read_target()?;
    if source == destination {
        return Err(ScriptPassError::SameSourceAndDestination {
            target: source.name().to_owned(),
        });
    }
    let sigma = cursor.read_f32()?;
    validate_sigma(sigma)?;
    let publish_scene_color = cursor.read_bool()?;
    Ok(PassCommand::Blur(
        BlurPass::new(source, destination)
            .with_name(name)
            .with_sigma(sigma)
            .with_publish_scene_color(publish_scene_color),
    ))
}

fn decode_draw_material_pass(cursor: &mut Cursor<'_>) -> Result<PassCommand, ScriptPassError> {
    let name = cursor.read_string()?;
    let tag_name = cursor.read_string()?;
    let tag = if tag_name.is_empty() {
        MaterialPassTag::OPAQUE
    } else {
        MaterialPassTag::new(tag_name)
    };
    let destination = cursor.read_target()?;
    let depth = if cursor.read_bool()? {
        Some(cursor.read_target()?)
    } else {
        None
    };
    let culling_mask = if cursor.read_bool()? {
        Some(cursor.read_u32()?)
    } else {
        None
    };
    Ok(PassCommand::DrawMaterialPass(
        DrawMaterialPass::new(tag, destination)
            .with_name(name)
            .with_depth(depth)
            .with_culling_mask(culling_mask),
    ))
}

fn validate_target(target: &AcaciaRenderTarget) -> Result<(), ScriptPassError> {
    if let TargetKind::Named(name) = &target.kind
        && (name.trim().is_empty() || name.len() > MAX_STRING_BYTES)
    {
        return Err(ScriptPassError::InvalidTargetName {
            name: name.as_ref().to_owned(),
        });
    }
    Ok(())
}

fn validate_color(color: Color) -> Result<(), ScriptPassError> {
    if color.r.is_finite() && color.g.is_finite() && color.b.is_finite() && color.a.is_finite() {
        Ok(())
    } else {
        Err(ScriptPassError::InvalidColor)
    }
}

fn validate_sigma(sigma: f32) -> Result<(), ScriptPassError> {
    if sigma.is_finite() && sigma >= 0.0 {
        Ok(())
    } else {
        Err(ScriptPassError::InvalidSigma { sigma })
    }
}

fn write_str(out: &mut Vec<u8>, value: &str) -> Result<(), ScriptPassError> {
    if value.len() > MAX_STRING_BYTES {
        return Err(ScriptPassError::InvalidTargetName { name: value.to_owned() });
    }
    let len = value.len() as u32;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

fn write_target(out: &mut Vec<u8>, target: &AcaciaRenderTarget) -> Result<(), ScriptPassError> {
    match &target.kind {
        TargetKind::CameraColor => out.push(TARGET_CAMERA_COLOR),
        TargetKind::CameraDepth => out.push(TARGET_CAMERA_DEPTH),
        TargetKind::CameraLdr => out.push(TARGET_CAMERA_LDR),
        TargetKind::FrameOutput => out.push(TARGET_FRAME_OUTPUT),
        TargetKind::Named(name) => {
            out.push(TARGET_NAMED);
            write_str(out, name.as_ref())?;
        }
    }
    Ok(())
}

fn write_color(out: &mut Vec<u8>, color: Color) {
    out.extend_from_slice(&color.r.to_le_bytes());
    out.extend_from_slice(&color.g.to_le_bytes());
    out.extend_from_slice(&color.b.to_le_bytes());
    out.extend_from_slice(&color.a.to_le_bytes());
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read_slice(&mut self, len: usize) -> Result<&'a [u8], ScriptPassError> {
        let end = self.offset.checked_add(len).ok_or(ScriptPassError::TruncatedBuffer)?;
        if end > self.bytes.len() {
            return Err(ScriptPassError::TruncatedBuffer);
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], ScriptPassError> {
        let slice = self.read_slice(N)?;
        let mut array = [0_u8; N];
        array.copy_from_slice(slice);
        Ok(array)
    }

    fn read_u8(&mut self) -> Result<u8, ScriptPassError> {
        Ok(self.read_array::<1>()?[0])
    }

    fn read_bool(&mut self) -> Result<bool, ScriptPassError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(ScriptPassError::InvalidBool { value }),
        }
    }

    fn read_u16(&mut self) -> Result<u16, ScriptPassError> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, ScriptPassError> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    fn read_f32(&mut self) -> Result<f32, ScriptPassError> {
        Ok(f32::from_le_bytes(self.read_array::<4>()?))
    }

    fn read_color(&mut self) -> Result<Color, ScriptPassError> {
        let color = Color::new(self.read_f32()?, self.read_f32()?, self.read_f32()?, self.read_f32()?);
        validate_color(color)?;
        Ok(color)
    }

    fn read_string(&mut self) -> Result<String, ScriptPassError> {
        let len = self.read_u32()? as usize;
        if len > MAX_STRING_BYTES {
            return Err(ScriptPassError::InvalidTargetName {
                name: format!("<{len} bytes>"),
            });
        }
        let raw = self.read_slice(len)?;
        let text = std::str::from_utf8(raw).map_err(|_| ScriptPassError::InvalidUtf8)?;
        Ok(text.to_owned())
    }

    fn read_target(&mut self) -> Result<AcaciaRenderTarget, ScriptPassError> {
        match self.read_u8()? {
            TARGET_CAMERA_COLOR => Ok(AcaciaRenderTarget::CAMERA_COLOR),
            TARGET_CAMERA_DEPTH => Ok(AcaciaRenderTarget::CAMERA_DEPTH),
            TARGET_CAMERA_LDR => Ok(AcaciaRenderTarget::CAMERA_LDR),
            TARGET_FRAME_OUTPUT => Ok(AcaciaRenderTarget::FRAME_OUTPUT),
            TARGET_NAMED => {
                let name = self.read_string()?;
                if name.trim().is_empty() {
                    return Err(ScriptPassError::InvalidTargetName { name });
                }
                Ok(AcaciaRenderTarget {
                    kind: TargetKind::Named(Cow::Owned(name)),
                })
            }
            tag => Err(ScriptPassError::UnknownTargetTag { tag }),
        }
    }

    fn finish(self) -> Result<(), ScriptPassError> {
        let remaining = self.bytes.len().saturating_sub(self.offset);
        if remaining > 0 {
            return Err(ScriptPassError::TrailingBytes { remaining });
        }
        Ok(())
    }
}
