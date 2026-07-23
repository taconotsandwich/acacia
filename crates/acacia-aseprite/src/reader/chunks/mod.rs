mod cel;
mod metadata;

pub(super) use cel::checked_image_length;

use crate::{AsepriteError, UserData};

use super::bytes::ByteReader;
use super::properties::parse_user_data;
use super::state::ParseState;

pub(super) const USER_DATA_CHUNK: u16 = 0x2020;

pub(super) fn parse_chunk(
    chunk_type: u16,
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
    frame: usize,
) -> Result<(), AsepriteError> {
    state.prepare_chunk(
        chunk_type == USER_DATA_CHUNK,
        chunk_type == 0x2006,
        reader.offset(),
    )?;
    match chunk_type {
        0x0004 => metadata::parse_current_compact_palette(reader, state)?,
        0x0011 => {
            return Err(AsepriteError::unsupported(
                reader.offset(),
                "unsupported six-bit palette chunk 0x0011",
            ));
        }
        0x2004 => metadata::parse_layer(reader, state, frame)?,
        0x2005 => cel::parse_cel(reader, state, frame)?,
        0x2006 => cel::parse_cel_extra(reader, state)?,
        0x2007 => metadata::parse_color_profile(reader, state)?,
        0x2008 => metadata::parse_external_files(reader, state)?,
        0x2016 => {
            return Err(AsepriteError::unsupported(
                reader.offset(),
                "unsupported mask chunk 0x2016",
            ));
        }
        0x2017 => {
            return Err(AsepriteError::unsupported(
                reader.offset(),
                "unused path chunk 0x2017",
            ));
        }
        0x2018 => metadata::parse_tags(reader, state)?,
        0x2019 => metadata::parse_palette(reader, state)?,
        USER_DATA_CHUNK => {
            let user_data: UserData = parse_user_data(reader)?;
            state.attach_user_data(user_data, reader.offset())?;
        }
        0x2022 => metadata::parse_slice(reader, state)?,
        0x2023 => metadata::parse_tileset(reader, state)?,
        other => {
            return Err(AsepriteError::unsupported(
                reader.offset(),
                format!("unknown chunk type {other:#06x}"),
            ));
        }
    }
    Ok(())
}
