//! The tree of segments and groups a music playlist plays. A path of child
//! indexes names an entry, and each row of the panel shows one. Only the runtime's
//! own validation decides what saves; stingers stay as they are.

use std::collections::BTreeMap;

use acacia_audio::{AudioEventDefinition, Instrument, SelectionMode};
use acacia_audio_event_model::{playlist::MusicPlaylist, playlist::PlaylistItem};
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{CollectionField, CollectionRecord, UiAction};

use crate::event::instrument_kind;
use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

use super::fields::{edit_event, error, number, refusal, show_part};

mod tree;

use tree::{
    TREE, entry_at, entry_text, insert, nest, read_entry, remove, segment, selection_word,
    sequence, shift, ungroup, unnest, wrap,
};
pub(super) use tree::{deepest, tree_rows};

pub(super) const MAKE: &str = "playlist-make";
pub(super) const REFERENCE: &str = "playlist-reference";
pub(super) const ADD_SEGMENT: &str = "playlist-add-segment";
pub(super) const ADD_GROUP: &str = "playlist-add-group";
pub(super) const REMOVE: &str = "playlist-remove";
pub(super) const UP: &str = "playlist-up";
pub(super) const DOWN: &str = "playlist-down";
pub(super) const INTO: &str = "playlist-into";
pub(super) const OUT: &str = "playlist-out";
pub(super) const WRAP: &str = "playlist-wrap";
pub(super) const UNGROUP: &str = "playlist-ungroup";
pub(super) const EVENT: &str = "playlist-event";
pub(super) const LOOPS: &str = "playlist-loops";
pub(super) const WEIGHT: &str = "playlist-weight";
pub(super) const SEQUENTIAL: &str = "playlist-sequential";
pub(super) const SHUFFLE: &str = "playlist-shuffle";
pub(super) const RANDOM: &str = "playlist-random";
pub(super) const RANDOM_NO_REPEAT: &str = "playlist-random-no-repeat";
pub(super) const PARAMETERS: &str = "playlist-parameters";
pub(super) const INHERIT_PARAMETERS: &str = "playlist-inherit-parameters";
pub(super) const INHERIT_BUS: &str = "playlist-inherit-bus";
const ROWS: &str = "playlist-rows";
const ROW: &str = "playlist-row";
const NOTE: &str = "playlist-note";
const PICKED: &str = "playlist-picked";
const SELECTION: &str = "playlist-selection";
const INHERITS: &str = "playlist-inherits";
const MAKE_PART: &str = "playlist-part-make";
const TREE_PART: &str = "playlist-part-tree";
const SEGMENT_PART: &str = "playlist-part-segment";
const GROUP_PART: &str = "playlist-part-group";

acacia_editor_rs::package_asset!("music/playlist.html");

audio_panel! {
    id: "acacia-audio.music.playlist",
    title: "Playlist",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/music/playlist.html",
    landmark: ROWS,
    order: 85,
    actions: &[
        MAKE, REFERENCE, ADD_SEGMENT, ADD_GROUP, REMOVE, UP, DOWN, INTO, OUT, WRAP, UNGROUP, EVENT,
        LOOPS, WEIGHT, SEQUENTIAL, SHUFFLE, RANDOM, RANDOM_NO_REPEAT, PARAMETERS,
        INHERIT_PARAMETERS, INHERIT_BUS, ROW,
    ],
    make: || Box::new(PlaylistPanel::default()),
}

fn playlist_of(event: &mut AudioEventDefinition) -> Result<&mut MusicPlaylist, Diagnostic> {
    match &mut event.instrument {
        Instrument::Playlist(playlist) => Ok(playlist),
        other => Err(error(
            "instrument",
            format!("A {} instrument has no playlist.", instrument_kind(other)),
        )),
    }
}

/// The instrument becomes a sequence with nothing in it, which does not save
/// until a segment joins it. What the runtime would refuse of an event without
/// voices is refused now, before the instrument goes.
pub(super) fn make_playlist(event: &mut AudioEventDefinition) -> Result<(), Diagnostic> {
    if matches!(event.instrument, Instrument::Playlist(_)) {
        return Ok(());
    }
    let playlist = |root| {
        Instrument::Playlist(MusicPlaylist {
            root,
            stingers: Default::default(),
            child: Default::default(),
        })
    };
    let mut held = event.clone();
    held.instrument = playlist(segment("segment"));
    held.validate().map_err(|reason| {
        error(
            "instrument",
            format!("This event cannot become a playlist: {reason}"),
        )
    })?;
    event.instrument = playlist(sequence(Vec::new()));
    Ok(())
}

/// The undo step of a gesture on the tree, for the buttons that make one.
fn gesture_label(id: &str) -> Option<&'static str> {
    match id {
        ADD_SEGMENT => Some("Add Playlist Segment"),
        ADD_GROUP => Some("Add Playlist Group"),
        REMOVE => Some("Remove Playlist Entry"),
        UP | DOWN => Some("Move Playlist Entry"),
        INTO => Some("Move Playlist Entry Into Group"),
        OUT => Some("Move Playlist Entry Out of Group"),
        WRAP => Some("Wrap Playlist Entry in Group"),
        UNGROUP => Some("Ungroup Playlist Entry"),
        _ => None,
    }
}

/// One gesture on the tree, and the entry it leaves selected. A segment takes the
/// event typed for new segments, and a new group holds one: a group holds at
/// least one child.
pub(super) fn apply_gesture(
    event: &mut AudioEventDefinition,
    selected: &[usize],
    id: &str,
    reference: &str,
) -> Result<Vec<usize>, Diagnostic> {
    let root = &mut playlist_of(event)?.root;
    let selected = deepest(root, selected);
    let selected = selected.as_slice();
    match id {
        ADD_SEGMENT => Ok(insert(root, selected, segment(reference))),
        ADD_GROUP => Ok(insert(root, selected, sequence(vec![segment(reference)]))),
        REMOVE => remove(root, selected),
        UP => Ok(shift(root, selected, false)),
        DOWN => Ok(shift(root, selected, true)),
        INTO => nest(root, selected),
        OUT => unnest(root, selected),
        WRAP => Ok(wrap(root, selected)),
        UNGROUP => ungroup(root, selected),
        _ => Ok(selected.to_vec()),
    }
}

/// `name=value` by commas or lines, as the other child options are typed.
pub(super) fn parse_parameters(text: &str) -> Result<BTreeMap<String, f32>, Diagnostic> {
    const FIELD: &str = "instrument.child.parameters";
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = part
                .split_once('=')
                .ok_or_else(|| error(FIELD, format!("'{part}' is not <parameter>=<value>.")))?;
            Ok((name.trim().to_owned(), number(FIELD, value)?))
        })
        .collect()
}

pub(super) fn parameters_text(parameters: &BTreeMap<String, f32>) -> String {
    parameters
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_loops(text: &str) -> Result<u32, Diagnostic> {
    text.trim().parse().map_err(|_| {
        error(
            TREE,
            format!("'{}' is not a loop count from 0 up.", text.trim()),
        )
    })
}

fn apply_to_entry(entry: &mut PlaylistItem, id: &str, text: &str) -> Result<(), Diagnostic> {
    match (entry, id) {
        (PlaylistItem::Segment { event, .. }, EVENT) => text.trim().clone_into(event),
        (PlaylistItem::Group { .. }, EVENT) => {
            return Err(error(TREE, "A group plays what it holds, not an event."));
        }
        (
            PlaylistItem::Segment { loop_count, .. } | PlaylistItem::Group { loop_count, .. },
            LOOPS,
        ) => *loop_count = parse_loops(text)?,
        (PlaylistItem::Segment { weight, .. } | PlaylistItem::Group { weight, .. }, WEIGHT) => {
            *weight = number(TREE, text)?;
        }
        _ => {}
    }
    Ok(())
}

/// The text of a field, on the selected entry or on the whole playlist.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    selected: &[usize],
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    let playlist = playlist_of(event)?;
    if id == PARAMETERS {
        playlist.child.parameters = parse_parameters(text)?;
        return Ok(());
    }
    let entry = entry_at(&mut playlist.root, selected)
        .ok_or_else(|| error(TREE, "No entry of the playlist is selected."))?;
    apply_to_entry(entry, id, text)
}

fn selection_of(id: &str) -> Option<SelectionMode> {
    match id {
        SEQUENTIAL => Some(SelectionMode::Sequential),
        SHUFFLE => Some(SelectionMode::Shuffle),
        RANDOM => Some(SelectionMode::Random),
        RANDOM_NO_REPEAT => Some(SelectionMode::RandomNoRepeat),
        _ => None,
    }
}

/// The press of a button that does not reshape the tree.
pub(super) fn apply_click(
    event: &mut AudioEventDefinition,
    selected: &[usize],
    id: &str,
) -> Result<(), Diagnostic> {
    if id == MAKE {
        return make_playlist(event);
    }
    let playlist = playlist_of(event)?;
    match id {
        INHERIT_PARAMETERS => {
            playlist.child.inherit_parameters = !playlist.child.inherit_parameters;
        }
        INHERIT_BUS => playlist.child.inherit_bus = !playlist.child.inherit_bus,
        _ => {
            let Some(mode) = selection_of(id) else {
                return Ok(());
            };
            match entry_at(&mut playlist.root, selected) {
                Some(PlaylistItem::Group { selection, .. }) => *selection = mode,
                _ => return Err(error(TREE, "Only a group picks among what it holds.")),
            }
        }
    }
    Ok(())
}

fn selection_text(selection: SelectionMode) -> String {
    let plays = match selection {
        SelectionMode::Sequential => "every child in order each pass",
        SelectionMode::Shuffle => "every child in a new order each pass",
        SelectionMode::Random => "one child by weight each pass",
        SelectionMode::RandomNoRepeat => "one child by weight each pass, never the same twice",
    };
    format!("{}: {plays}", selection_word(selection))
}

fn inherits_text(inherit_parameters: bool, inherit_bus: bool) -> &'static str {
    match (inherit_parameters, inherit_bus) {
        (false, false) => "Each segment keeps its own parameters and bus",
        (true, false) => "Each segment follows the parent's parameters, on its own bus",
        (false, true) => "Each segment keeps its own parameters, on the parent's bus",
        (true, true) => "Each segment follows the parent's parameters, on the parent's bus",
    }
}

/// Why the tree does not save, or what the button in place of a tree would do.
fn note_text(event: &AudioEventDefinition) -> String {
    match event.instrument {
        Instrument::Playlist(_) => refusal(event),
        _ => format!(
            "This event plays a {} instrument. A playlist takes its place.",
            instrument_kind(&event.instrument)
        ),
    }
}

#[derive(Default)]
struct PlaylistPanel {
    selected: Vec<usize>,
    /// What a new segment will play. It is no part of the document until then.
    reference: String,
}

impl PlaylistPanel {
    fn show(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        host.set_text(REFERENCE, &self.reference)?;
        match &event.instrument {
            Instrument::Playlist(playlist) => {
                self.selected = deepest(&playlist.root, &self.selected);
                host.set_text(PARAMETERS, &parameters_text(&playlist.child.parameters))?;
                self.show_entry(host, playlist)?;
            }
            _ => self.selected.clear(),
        }
        self.show_readouts(host, &event)
    }

    /// The fields of the selected entry.
    fn show_entry(&self, host: &PanelHost<'_>, playlist: &MusicPlaylist) -> Result<(), String> {
        let (event, loop_count, weight) = match read_entry(&playlist.root, &self.selected) {
            Some(PlaylistItem::Segment {
                event,
                loop_count,
                weight,
            }) => (event.as_str(), *loop_count, *weight),
            Some(PlaylistItem::Group {
                loop_count, weight, ..
            }) => ("", *loop_count, *weight),
            None => return Ok(()),
        };
        host.set_text(EVENT, event)?;
        host.set_text(LOOPS, &loop_count.to_string())?;
        host.set_text(WEIGHT, &weight.to_string())
    }

    /// Everything but the fields, which may be being typed into.
    fn show_readouts(
        &self,
        host: &PanelHost<'_>,
        event: &AudioEventDefinition,
    ) -> Result<(), String> {
        host.set_text(NOTE, &note_text(event))?;
        let playlist = match &event.instrument {
            Instrument::Playlist(playlist) => Some(playlist),
            _ => None,
        };
        show_part(host, MAKE_PART, playlist.is_none())?;
        show_part(host, TREE_PART, playlist.is_some())?;
        let Some(playlist) = playlist else {
            host.presentation.replace_collection(ROWS, &[])?;
            return Ok(());
        };
        let records: Vec<_> = tree_rows(&playlist.root)
            .into_iter()
            .enumerate()
            .map(|(key, row)| {
                let class = if row.path == self.selected {
                    "picked"
                } else {
                    ""
                };
                CollectionRecord::new(
                    key as i64,
                    vec![
                        CollectionField::new("label", row.label),
                        CollectionField::new("class", class),
                    ],
                )
            })
            .collect();
        host.presentation.replace_collection(ROWS, &records)?;
        let entry = read_entry(&playlist.root, &self.selected);
        show_part(
            host,
            SEGMENT_PART,
            matches!(entry, Some(PlaylistItem::Segment { .. })),
        )?;
        show_part(
            host,
            GROUP_PART,
            matches!(entry, Some(PlaylistItem::Group { .. })),
        )?;
        if let Some(PlaylistItem::Group { selection, .. }) = entry {
            host.set_text(SELECTION, &selection_text(*selection))?;
        }
        host.set_text(
            PICKED,
            &entry.map_or_else(String::new, |entry| {
                format!("Selected: {}", entry_text(entry))
            }),
        )?;
        host.set_text(
            INHERITS,
            inherits_text(
                playlist.child.inherit_parameters,
                playlist.child.inherit_bus,
            ),
        )
    }

    /// One gesture on the tree is one journaled step. At an end of a list nothing
    /// moved, so there is no step to undo.
    fn commit(&mut self, host: &mut PanelHost<'_>, id: &str, label: &str) -> Result<(), String> {
        let before: AudioEventDefinition = host.document.read()?;
        let mut event = before.clone();
        let selected = match apply_gesture(&mut event, &self.selected, id, &self.reference) {
            Ok(selected) => selected,
            Err(refused) => {
                host.document.report(refused);
                return Ok(());
            }
        };
        if event != before && host.document.write(label, event)? {
            self.selected = selected;
        }
        self.show(host)
    }

    fn pick(&mut self, host: &mut PanelHost<'_>, action: &UiAction<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let row = action
            .event
            .collection_key
            .get()
            .and_then(|key| usize::try_from(key.integer).ok());
        if let (Some(row), Instrument::Playlist(playlist)) = (row, &event.instrument)
            && let Some(row) = tree_rows(&playlist.root).into_iter().nth(row)
        {
            self.selected = row.path;
        }
        self.show(host)
    }
}

impl AudioPanel for PlaylistPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        self.show(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        let selected = self.selected.clone();
        if let Some(text) = action_text(&action)? {
            if id == REFERENCE {
                self.reference = text;
                return Ok(());
            }
            return match edit_event(host, |event| apply_text(event, &selected, id, &text))? {
                // A field keeps what is being typed into it.
                Some(event) => self.show_readouts(host, &event),
                None => Ok(()),
            };
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        if id == ROW {
            return self.pick(host, &action);
        }
        if let Some(label) = gesture_label(id) {
            return self.commit(host, id, label);
        }
        if edit_event(host, |event| apply_click(event, &selected, id))?.is_some() {
            return self.show(host);
        }
        Ok(())
    }
}
