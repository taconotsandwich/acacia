pub use acacia_animation3d::clip_source::ClipSource;
pub use acacia_animation3d::montage::{
    BlendCurve, BlendParams, InvalidMontage, Montage, MontageDescriptor, MontageEventDescriptor,
    MontageInterruption, MontagePhase, MontageSectionDescriptor, MontageSource, SlotReplacement,
};
pub use acacia_core::playback::{PlaybackContribution, PlaybackResult, PlaybackStop};
use toml_edit::{DocumentMut, Item, Table, Value};

mod draft;
pub use draft::{MontageEditorSession, MontageEditorSnapshot};
mod preview;
pub(crate) use preview::preview_server;
pub use preview::{
    MontagePlayer, MontagePreviewAction, MontagePreviewPlayback, MontagePreviewRequest,
    MontagePreviewSnapshot,
};

/// An editor draft. Edits do not write files or replace the imported montage.
#[derive(Debug, Clone)]
pub struct MontageDocument {
    bytes: Vec<u8>,
    source: MontageSource,
}

/// One authored change. A draft may be invalid in between; applying it may not.
#[derive(Debug, Clone)]
pub enum MontageEdit {
    Slot(String),
    RootMotion(bool),
    BlendIn(BlendParams),
    BlendOut(BlendParams),
    BlendOutTrigger(f32),
    Interruption(MontageInterruption),
    AddSection(MontageSectionDescriptor),
    /// Renaming a section also renames the links to it.
    SetSection {
        index: usize,
        section: MontageSectionDescriptor,
    },
    /// The first section is where playback enters, so order is authored.
    MoveSection {
        index: usize,
        by: isize,
    },
    /// Links to the removed section are cleared; the last section stays.
    RemoveSection {
        index: usize,
    },
    AddEvent {
        section: usize,
        event: MontageEventDescriptor,
    },
    SetEvent {
        section: usize,
        index: usize,
        event: MontageEventDescriptor,
    },
    RemoveEvent {
        section: usize,
        index: usize,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum MontageAuthoringError {
    #[error(transparent)]
    Project(#[from] acacia_editor::project::EditorProjectError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid montage source: {0}")]
    Source(String),
    #[error("montage section {0} does not exist")]
    SectionIndex(usize),
    #[error("montage event {0} does not exist")]
    EventIndex(usize),
    #[error("a montage keeps at least one section")]
    LastSection,
    #[error("no montage is open")]
    NoOpenMontage,
    #[error("apply or discard the open montage draft first")]
    UnsavedDraft,
    #[error("the montage source changed outside this editor; reload it before saving")]
    ExternalSourceChange,
    #[error(transparent)]
    Validation(#[from] InvalidMontage),
}

impl MontageDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self, MontageAuthoringError> {
        let text = std::str::from_utf8(bytes).map_err(source_error)?;
        let source: MontageSource = toml::from_str(text).map_err(source_error)?;
        source.validate_header()?;
        Ok(Self {
            bytes: bytes.to_vec(),
            source,
        })
    }

    pub fn new(descriptor: MontageDescriptor) -> Result<Self, MontageAuthoringError> {
        let text = render(&MontageSource::new(descriptor))?.to_string();
        Self::parse(text.as_bytes())
    }

    pub fn descriptor(&self) -> &MontageDescriptor {
        &self.source.montage
    }

    pub fn source_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The runtime montage this draft compiles to.
    pub fn compile(
        &self,
        clip_duration: impl Fn(&ClipSource) -> Option<f32>,
    ) -> Result<Montage, MontageAuthoringError> {
        Ok(self.source.montage.compile(clip_duration)?)
    }

    /// Check the saved revision, not the current draft bytes, before applying a write.
    pub fn check_saved_source(saved: &[u8], current: &[u8]) -> Result<(), MontageAuthoringError> {
        if saved == current {
            Ok(())
        } else {
            Err(MontageAuthoringError::ExternalSourceChange)
        }
    }

    /// Change only what the edit changed: untouched values keep their comments.
    pub fn edited(&self, edit: MontageEdit) -> Result<Self, MontageAuthoringError> {
        let mut descriptor = self.source.montage.clone();
        apply_edit(&mut descriptor, edit)?;
        let next = render(&MontageSource::new(descriptor.clone()))?;
        let mut document = std::str::from_utf8(&self.bytes)
            .map_err(source_error)?
            .parse::<DocumentMut>()
            .map_err(source_error)?;
        merge_table(document.as_table_mut(), next.as_table());
        let merged = Self::parse(document.to_string().as_bytes())?;
        if merged.descriptor() == &descriptor {
            return Ok(merged);
        }
        // Hand-authored layout the merge cannot follow: comments give way to the edit.
        Self::parse(next.to_string().as_bytes())
    }
}

fn apply_edit(
    descriptor: &mut MontageDescriptor,
    edit: MontageEdit,
) -> Result<(), MontageAuthoringError> {
    let sections = &mut descriptor.sections;
    match edit {
        MontageEdit::Slot(slot) => descriptor.slot = slot,
        MontageEdit::RootMotion(root_motion) => descriptor.root_motion = root_motion,
        MontageEdit::BlendIn(blend) => descriptor.blend_in = blend,
        MontageEdit::BlendOut(blend) => descriptor.blend_out = blend,
        MontageEdit::BlendOutTrigger(trigger) => descriptor.blend_out_trigger = trigger,
        MontageEdit::Interruption(interruption) => descriptor.interruption = interruption,
        MontageEdit::AddSection(section) => sections.push(section),
        MontageEdit::SetSection { index, section } => {
            let current = sections
                .get_mut(index)
                .ok_or(MontageAuthoringError::SectionIndex(index))?;
            let previous = std::mem::replace(current, section);
            let renamed = sections[index].name.clone();
            if previous.name != renamed {
                relink(sections, &previous.name, Some(&renamed));
            }
        }
        MontageEdit::MoveSection { index, by } => {
            let target = index
                .checked_add_signed(by)
                .filter(|target| *target < sections.len() && index < sections.len())
                .ok_or(MontageAuthoringError::SectionIndex(index))?;
            let section = sections.remove(index);
            sections.insert(target, section);
        }
        MontageEdit::RemoveSection { index } => {
            if index >= sections.len() {
                return Err(MontageAuthoringError::SectionIndex(index));
            }
            if sections.len() == 1 {
                return Err(MontageAuthoringError::LastSection);
            }
            let removed = sections.remove(index);
            relink(sections, &removed.name, None);
        }
        MontageEdit::AddEvent { section, event } => {
            sections
                .get_mut(section)
                .ok_or(MontageAuthoringError::SectionIndex(section))?
                .events
                .push(event);
        }
        MontageEdit::SetEvent {
            section,
            index,
            event,
        } => {
            *sections
                .get_mut(section)
                .ok_or(MontageAuthoringError::SectionIndex(section))?
                .events
                .get_mut(index)
                .ok_or(MontageAuthoringError::EventIndex(index))? = event;
        }
        MontageEdit::RemoveEvent { section, index } => {
            let events = &mut sections
                .get_mut(section)
                .ok_or(MontageAuthoringError::SectionIndex(section))?
                .events;
            if index >= events.len() {
                return Err(MontageAuthoringError::EventIndex(index));
            }
            events.remove(index);
        }
    }
    Ok(())
}

fn relink(sections: &mut [MontageSectionDescriptor], from: &str, to: Option<&str>) {
    for section in sections {
        if section.next_section.as_deref() == Some(from) {
            section.next_section = to.map(str::to_owned);
        }
    }
}

fn source_error(error: impl std::fmt::Display) -> MontageAuthoringError {
    MontageAuthoringError::Source(error.to_string())
}

fn render(source: &MontageSource) -> Result<DocumentMut, MontageAuthoringError> {
    let mut document = toml::to_string(source)
        .map_err(source_error)?
        .parse::<DocumentMut>()
        .map_err(source_error)?;
    shorten_floats(document.as_table_mut());
    Ok(document)
}

/// The serializer widens each `f32`, which would write 0.2 as 0.20000000298023224.
pub(crate) fn shorten_floats(table: &mut Table) {
    for (_, item) in table.iter_mut() {
        match item {
            Item::Value(value) => shorten_float(value),
            Item::Table(table) => shorten_floats(table),
            Item::ArrayOfTables(tables) => tables.iter_mut().for_each(shorten_floats),
            Item::None => {}
        }
    }
}

fn shorten_float(value: &mut Value) {
    match value {
        Value::Float(float) => {
            let shortest = (*float.value() as f32).to_string();
            *value = shortest
                .parse::<f64>()
                .expect("a printed f32 parses")
                .into();
        }
        Value::Array(array) => array.iter_mut().for_each(shorten_float),
        Value::InlineTable(table) => table.iter_mut().for_each(|(_, value)| shorten_float(value)),
        _ => {}
    }
}

/// Make `current` say what `next` says, keeping the keys, comments and layout of
/// everything that stayed. Array entries are matched by position.
pub(crate) fn merge_table(current: &mut Table, next: &Table) {
    let stale: Vec<String> = current
        .iter()
        .filter(|(key, _)| !next.contains_key(key))
        .map(|(key, _)| key.to_owned())
        .collect();
    for key in stale {
        current.remove(&key);
    }
    for (key, item) in next.iter() {
        match (current.get_mut(key), item) {
            (Some(Item::Table(current)), Item::Table(next)) => merge_table(current, next),
            (Some(Item::ArrayOfTables(current)), Item::ArrayOfTables(next)) => {
                while current.len() > next.len() {
                    current.remove(current.len() - 1);
                }
                for (index, next) in next.iter().enumerate() {
                    match current.get_mut(index) {
                        Some(current) => merge_table(current, next),
                        None => current.push(unplaced_table(next)),
                    }
                }
            }
            (Some(Item::Value(current)), Item::Value(next)) => merge_value(current, next),
            (Some(Item::Value(current)), Item::Table(next)) => {
                merge_value(
                    current,
                    &Value::InlineTable(next.clone().into_inline_table()),
                );
            }
            (_, Item::Table(next)) => {
                current.insert(key, Item::Table(unplaced_table(next)));
            }
            (_, Item::ArrayOfTables(next)) => {
                let mut tables = toml_edit::ArrayOfTables::new();
                for next in next.iter() {
                    tables.push(unplaced_table(next));
                }
                current.insert(key, Item::ArrayOfTables(tables));
            }
            _ => {
                current.insert(key, item.clone());
            }
        }
    }
}

fn merge_value(current: &mut Value, next: &Value) {
    if !same_value(current, next) {
        let decor = current.decor().clone();
        *current = next.clone();
        *current.decor_mut() = decor;
    }
}

fn same_value(left: &Value, right: &Value) -> bool {
    if let (Some(left), Some(right)) = (left.as_float(), right.as_float()) {
        return left == right;
    }
    let bare = |value: &Value| {
        let mut value = value.clone();
        value.decor_mut().clear();
        value.to_string()
    };
    bare(left) == bare(right)
}

/// A table from another document, forgetting where it stood there: a document
/// prints its tables by position, so a foreign one would land under the wrong parent.
fn unplaced_table(table: &Table) -> Table {
    let mut table = table.clone();
    forget_positions(&mut table);
    table
}

fn forget_positions(table: &mut Table) {
    table.set_position(None);
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(table) => forget_positions(table),
            Item::ArrayOfTables(tables) => tables.iter_mut().for_each(forget_positions),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/montage_authoring.rs"]
mod tests;
