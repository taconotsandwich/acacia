//! The popup a color or date-like input picks its value in.
//!
//! A browser shows these inputs' pickers in a window of its own; the engine
//! draws one popup per canvas instead. At most one input picks at a time, so
//! the first input to open it makes it and each later opening points it at
//! the input that asked, after closing it for the one before. It is an
//! internal `popover="auto"` node under the document root, so it is laid out,
//! placed against its input, light-dismissed and closed by Escape like any
//! other auto popover, and like a `title` hint it raises no `toggle` an
//! author could listen for.
//!
//! Its box is styled as the owning input's `::-acacia-picker`. What it holds
//! is the runtime's own, in sections made the first time an input needs
//! them: the user-agent picker sheet styles them, and an author reaches them
//! through the box around them, by what it inherits.

use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIEventKey, UILengthPercentage, UIPopupAlignment, UIPopupPlacement,
    UIPopupReason, UIPopupSide, UIPropertyId, UIValue,
};

use crate::action_events::{UIActionSink, UIActionSource};
use crate::mounted::{MountedDom, MountedUIInstance};
use crate::popup::UIPopupAnchor;
use crate::systems::popup::PopupOpening;

use super::date_time::{self, DateKind};
use super::{ControlKind, calendar, color, control_kind, date_field, file};

/// The attribute a picker node names what it is in.
pub const PART: &str = crate::mounted::picker::PART;

/// One kind of thing the popup holds, made once and shown for the inputs
/// that pick with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerSection {
    /// The colour area, hue strip, alpha strip and value of a color input.
    Color,
    /// The calendar of a month a date, week or local date and time is
    /// picked in.
    Calendar,
    /// The months of a year a month is picked in.
    Months,
    /// The hours, minutes and seconds a time is picked in.
    Clock,
}

impl PickerSection {
    fn part(self) -> &'static str {
        match self {
            PickerSection::Color => "color",
            PickerSection::Calendar => "calendar",
            PickerSection::Months => "months",
            PickerSection::Clock => "time",
        }
    }
}

/// The canvas's input picker: its popup, the sections made in it, and what
/// the input it is open for is in the middle of.
#[derive(Debug)]
pub struct InputPicker {
    host: u32,
    owner: Option<u32>,
    /// The input the popup was last opened for, kept after it closes: the
    /// popup's box stays that input's `::-acacia-picker`, closed or not.
    styled_for: Option<u32>,
    sections: Vec<(PickerSection, Vec<u32>)>,
    /// The value the owner held when the popup opened for it, which a
    /// cancelled pick goes back to and a committed one is compared with.
    opened_value: String,
    pub(crate) color: color::ColorSession,
    pub(crate) date: calendar::DateSession,
}

impl InputPicker {
    /// The popup node.
    pub fn host(&self) -> u32 {
        self.host
    }

    /// The input whose `::-acacia-picker` the popup is, open or closed.
    pub(crate) fn styled_for(&self) -> Option<u32> {
        self.styled_for
    }

    /// The input the popup is open for.
    pub fn owner(&self) -> Option<u32> {
        self.owner
    }

    /// The nodes of `section`, in the order it made them, or none before it
    /// is made.
    pub fn section(&self, section: PickerSection) -> &[u32] {
        self.sections
            .iter()
            .find(|(made, _)| *made == section)
            .map_or(&[], |(_, nodes)| nodes.as_slice())
    }
}

/// Whether `input` is a control this popup picks for.
pub fn picks_for(view: MountedDom<'_>, input: u32) -> bool {
    matches!(
        control_kind(view, input),
        Some(ControlKind::Color | ControlKind::DateTime)
    )
}

/// The value of `input`, an input this popup picks for.
pub fn value(view: MountedDom<'_>, input: u32) -> &str {
    view.value(input, color::VALUE).unwrap_or_default()
}

/// Write `text` as `input`'s value from a script, sanitized as the input
/// sanitizes what it is given, reporting whether the value changed. An open
/// popup shows the value written.
pub fn set_value(state: &mut MountedUIInstance, input: u32, text: &str) -> bool {
    let changed = write_value(state, input, text);
    if changed && is_open_for(state.view(), input) {
        match control_kind(state.view(), input) {
            Some(ControlKind::Color) => color::picker_opened(state, input),
            Some(ControlKind::DateTime) => calendar::picker_opened(state, input),
            _ => {}
        }
    }
    changed
}

/// What a write of `value` to `input`'s `name` stores instead, when `input`
/// is an input this popup picks for being given a value: the value its type
/// sanitizes it to.
pub(crate) fn sanitize_write(view: MountedDom<'_>, input: u32, name: &str, value: &str) -> Option<String> {
    color::sanitize_write(view, input, name, value).or_else(|| date_time::sanitize_write(view, input, name, value))
}

/// Bring `input`'s value and face up to date after `name` was written, or
/// taken away when `cleared`. A value written to a color input was already
/// sanitized on its way in.
pub(crate) fn attribute_written(state: &mut MountedUIInstance, input: u32, name: &str, cleared: bool) {
    if cleared || name != color::VALUE {
        color::mode_changed(state, input, name);
    }
    date_field::attribute_changed(state, input, name);
    file::attribute_changed(state, input, name);
}

/// Bring every picking input's value to what its type sanitizes it to, and
/// show each date-like and file input's face.
pub(crate) fn initialize(state: &mut MountedUIInstance) {
    for input in 0..state.node_count() as u32 {
        initialize_one(state, input);
    }
}

/// Bring `input`'s value, when it picks with this popup, to what its type
/// sanitizes it to, and show its face; a file input shows that it holds no
/// files yet.
pub(crate) fn initialize_one(state: &mut MountedUIInstance, input: u32) {
    match control_kind(state.view(), input) {
        Some(ControlKind::Color) => color::initialize_one(state, input),
        Some(ControlKind::DateTime) => date_field::initialize_one(state, input),
        _ => file::initialize_one(state, input),
    }
}

/// Put `input` back as a form reset does (HTML §4.10.5.1.18 and the reset
/// algorithm of each type): a file input holds no files, and a color or
/// date-like input takes its written `value` again, sanitized. Reports
/// whether it changed.
pub(crate) fn reset(state: &mut MountedUIInstance, input: u32) -> bool {
    if file::is_file(state.view(), input) {
        return file::choose(state, input, Vec::new());
    }
    let written = state.dom().nodes[input as usize]
        .attribute(color::VALUE)
        .unwrap_or_default()
        .to_owned();
    set_value(state, input, &written)
}

/// The input the popup is open for, if it is open.
pub fn open_owner(state: &MountedUIInstance) -> Option<u32> {
    let picker = state.input_picker.as_ref()?;
    picker.owner.filter(|_| state.popups.is_open(picker.host))
}

/// Whether the popup is open for `input`.
pub fn is_open_for(view: MountedDom<'_>, input: u32) -> bool {
    view.popups
        .iter()
        .any(|open| view.is_picker_node(open.node) && open.anchor == UIPopupAnchor::Element(input))
}

/// The picker node at or above `node` that names its part, with the part.
pub fn part_at(view: MountedDom<'_>, node: u32) -> Option<(u32, &str)> {
    let mut current = Some(node);
    while let Some(at) = current.filter(|&at| view.is_picker_node(at)) {
        if let Some(part) = view.value(at, PART) {
            return Some((at, part));
        }
        current = view.parent(at);
    }
    None
}

/// Open the popup for `input`, closing it for any other input first.
/// Answers whether it opened.
pub fn open(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    input: u32,
    modifiers: UIActionModifiers,
) -> bool {
    if !picks_for(state.view(), input) || state.is_disabled(input) || is_open_for(state.view(), input) {
        return false;
    }
    if let Some(host) = state.input_picker.as_ref().map(InputPicker::host)
        && state.popups.is_open(host)
    {
        crate::systems::popup::close(
            state,
            stream.as_deref_mut(),
            canvas,
            host,
            UIPopupReason::Replaced,
            modifiers,
        );
    }
    let host = match state.input_picker.as_ref() {
        Some(picker) => picker.host,
        None => {
            let host = state.push_picker_node(None, "picker");
            state.input_picker = Some(InputPicker {
                host,
                owner: None,
                styled_for: None,
                sections: Vec::new(),
                opened_value: String::new(),
                color: color::ColorSession::default(),
                date: calendar::DateSession::default(),
            });
            host
        }
    };
    let opened_value = state.view().value(input, color::VALUE).unwrap_or_default().to_owned();
    {
        let picker = state.input_picker.as_mut().expect("the picker was just made");
        picker.owner = Some(input);
        picker.styled_for = Some(input);
        picker.opened_value = opened_value;
    }
    let wanted: &[PickerSection] = match DateKind::of(state.view(), input) {
        Some(kind) => calendar::sections(kind),
        None => &[PickerSection::Color],
    };
    for &section in wanted {
        ensure_section(state, section);
    }
    let sections: Vec<(PickerSection, u32)> = state
        .input_picker
        .as_ref()
        .map(|picker| {
            picker
                .sections
                .iter()
                .map(|(section, nodes)| (*section, nodes[0]))
                .collect()
        })
        .unwrap_or_default();
    for (section, node) in sections {
        state.set_picker_shown(node, wanted.contains(&section));
    }
    if control_kind(state.view(), input) == Some(ControlKind::Color) {
        color::picker_opened(state, input);
    } else {
        calendar::picker_opened(state, input);
    }
    state.restyle_picker(host);
    let mut opening = PopupOpening::authored(state, host, UIPopupReason::Invoke);
    opening.anchor = UIPopupAnchor::Element(input);
    opening.within = Some(input);
    if !state.view().live_node(host).is_some_and(|live| live.state().styled) {
        opening.placement = UIPopupPlacement {
            side: UIPopupSide::Bottom,
            alignment: UIPopupAlignment::Start,
            offset: UILengthPercentage::px(2.0),
        };
    }
    crate::systems::popup::open_as(state, stream, canvas, host, opening, modifiers)
}

/// Close the popup for whichever input it is open for, for `reason`.
pub fn close(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    reason: UIPopupReason,
    modifiers: UIActionModifiers,
) -> bool {
    let Some(host) = state.input_picker.as_ref().map(InputPicker::host) else {
        return false;
    };
    state.popups.is_open(host) && crate::systems::popup::close(state, stream, canvas, host, reason, modifiers)
}

/// What closing the popup does to the input it was open for. A color
/// input's picks are committed as the popup closes: a cancelled pick puts
/// back the value it opened with, and any other close commits what was
/// picked, which is `change` when it differs from that value. A date-like
/// input committed each pick as it was made.
/// `asked` is the popup the close was asked of, which went for `reason`;
/// the popup goes with it when it was opened from there.
pub(crate) fn closed(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    asked: u32,
    closed: &[u32],
    reason: UIPopupReason,
    modifiers: UIActionModifiers,
) {
    let Some(picker) = state.input_picker.as_mut() else {
        return;
    };
    if !closed.contains(&picker.host) {
        return;
    }
    let reason = if asked == picker.host {
        reason
    } else {
        UIPopupReason::OwnerUnmounted
    };
    picker.color.grab = None;
    let Some(input) = picker.owner.take() else {
        return;
    };
    let opened = std::mem::take(&mut picker.opened_value);
    let current = state.view().value(input, color::VALUE).unwrap_or_default().to_owned();
    if current == opened || control_kind(state.view(), input) != Some(ControlKind::Color) {
        return;
    }
    if matches!(reason, UIPopupReason::Cancel | UIPopupReason::Escape) {
        if write_value(state, input, &opened) {
            push_value_event(
                stream,
                state,
                canvas,
                input,
                UIEventKey::input(UIPropertyId::VALUE),
                modifiers,
            );
        }
    } else {
        push_value_event(
            stream,
            state,
            canvas,
            input,
            UIEventKey::change(UIPropertyId::VALUE),
            modifiers,
        );
    }
}

/// Write `value` as `input`'s value, sanitized as its type sanitizes every
/// value it is given, reporting whether it changed.
pub(crate) fn write_value(state: &mut MountedUIInstance, input: u32, value: &str) -> bool {
    let changed = state
        .live_node_mut(input)
        .is_some_and(|mut live| live.set_value(color::VALUE, value));
    if changed && let Some(mut live) = state.live_node_mut(input) {
        live.mark_dirty(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
    }
    changed
}

/// Publish `input`'s value as `key`: `input` while the user picks, `change`
/// once the pick is committed.
pub fn push_value_event(
    stream: Option<&mut UIActionSink<'_>>,
    state: &MountedUIInstance,
    canvas: acacia_core::Entity,
    input: u32,
    key: UIEventKey,
    modifiers: UIActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let value = state.view().value(input, color::VALUE).unwrap_or_default();
    let Some(text) = stream.push_text(value) else {
        return;
    };
    crate::systems::push_ui_event(
        state,
        Some(stream),
        canvas,
        UIActionSource::new(state, input),
        state.target_window,
        key,
        modifiers,
        UIActionPayloadData::Value(UIValue::text(text)),
    );
}

/// Make `section` in the popup the first time an input needs it.
fn ensure_section(state: &mut MountedUIInstance, section: PickerSection) {
    let Some(host) = state.input_picker.as_ref().map(InputPicker::host) else {
        return;
    };
    if state
        .input_picker
        .as_ref()
        .is_some_and(|picker| !picker.section(section).is_empty())
    {
        return;
    }
    let root = state.push_picker_node(Some(host), section.part());
    let mut nodes = vec![root];
    match section {
        PickerSection::Color => color::build_section(state, root, &mut nodes),
        PickerSection::Calendar | PickerSection::Months | PickerSection::Clock => {
            calendar::build(state, section, root, &mut nodes);
        }
    }
    if let Some(picker) = state.input_picker.as_mut() {
        picker.sections.push((section, nodes));
    }
}
