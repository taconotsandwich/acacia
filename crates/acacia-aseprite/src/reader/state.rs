use std::collections::VecDeque;

use crate::{AsepriteDocument, AsepriteFrame, AsepriteHeader, PaletteEntry, UserData};

#[derive(Debug, Clone, Copy)]
pub(super) enum UserTarget {
    Document,
    Layer(usize),
    Cel { frame: usize, cel: usize },
    Tag(usize),
    Slice(usize),
    Tileset(usize),
    Tile { tileset: usize, tile: usize },
}

pub(super) struct ParseState {
    pub(super) document: AsepriteDocument,
    pub(super) palette: Vec<PaletteEntry>,
    pub(super) last_target: Option<UserTarget>,
    pub(super) pending_user_targets: VecDeque<UserTarget>,
    pub(super) pending_user_data_started: bool,
    pub(super) palette_seen: bool,
}

impl ParseState {
    pub(super) fn new(header: AsepriteHeader, palette_size: usize) -> Self {
        let palette = vec![
            PaletteEntry {
                rgba: [0, 0, 0, 255],
                name: None,
            };
            palette_size
        ];
        Self {
            document: AsepriteDocument {
                header,
                layers: Vec::new(),
                frames: Vec::new(),
                tags: Vec::new(),
                slices: Vec::new(),
                tilesets: Vec::new(),
                external_files: Vec::new(),
                user_data: UserData::default(),
            },
            palette,
            last_target: None,
            pending_user_targets: VecDeque::new(),
            pending_user_data_started: false,
            palette_seen: false,
        }
    }

    pub(super) fn begin_frame(&mut self, duration_ms: u16) -> usize {
        let index = self.document.frames.len();
        self.document.frames.push(AsepriteFrame {
            duration_ms,
            cels: Vec::new(),
            palette: Vec::new(),
        });
        index
    }

    pub(super) fn end_frame(
        &mut self,
        frame: usize,
        offset: usize,
    ) -> Result<(), crate::AsepriteError> {
        self.finish_pending_user_data(offset)?;
        self.document.frames[frame].palette = self.palette.clone();
        self.pending_user_targets.clear();
        self.pending_user_data_started = false;
        self.last_target = None;
        Ok(())
    }

    pub(super) fn prepare_chunk(
        &mut self,
        is_user_data: bool,
        preserves_last_target: bool,
        offset: usize,
    ) -> Result<(), crate::AsepriteError> {
        if !is_user_data {
            self.finish_pending_user_data(offset)?;
            self.pending_user_targets.clear();
            self.pending_user_data_started = false;
            if !preserves_last_target {
                self.last_target = None;
            }
        }
        Ok(())
    }

    pub(super) fn attach_user_data(
        &mut self,
        user_data: UserData,
        offset: usize,
    ) -> Result<(), crate::AsepriteError> {
        let target = if let Some(target) = self.pending_user_targets.pop_front() {
            self.pending_user_data_started = true;
            target
        } else {
            self.last_target.take().ok_or_else(|| {
                crate::AsepriteError::invalid(offset, "user-data chunk has no supported target")
            })?
        };
        match target {
            UserTarget::Document => self.document.user_data = user_data,
            UserTarget::Layer(index) => self.document.layers[index].user_data = user_data,
            UserTarget::Cel { frame, cel } => {
                self.document.frames[frame].cels[cel].user_data = user_data;
            }
            UserTarget::Tag(index) => self.document.tags[index].user_data = user_data,
            UserTarget::Slice(index) => self.document.slices[index].user_data = user_data,
            UserTarget::Tileset(index) => self.document.tilesets[index].user_data = user_data,
            UserTarget::Tile { tileset, tile } => {
                self.document.tilesets[tileset].tile_user_data[tile] = user_data;
            }
        }
        Ok(())
    }

    fn finish_pending_user_data(&self, offset: usize) -> Result<(), crate::AsepriteError> {
        if self.pending_user_data_started && !self.pending_user_targets.is_empty() {
            return Err(crate::AsepriteError::invalid(
                offset,
                format!(
                    "user-data sequence ends with {} targets missing",
                    self.pending_user_targets.len()
                ),
            ));
        }
        Ok(())
    }
}
