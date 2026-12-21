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

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIEventKey, UILengthPercentage, UIPopupAlignment, UIPopupPlacement,
    UIPopupReason, UIPopupSide, UIPropertyId, UIValue,
};

use crate::action_events::{UIActionSink, UIActionSource};
use crate::components::{UIComputedStyle, UIElement};
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::mounted::MountedUIInstance;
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
    host: Entity,
    owner: Option<Entity>,
    /// The input the popup was last opened for, kept after it closes: the
    /// popup's box stays that input's `::-acacia-picker`, closed or not.
    styled_for: Option<Entity>,
    sections: Vec<(PickerSection, Vec<Entity>)>,
    /// The value the owner held when the popup opened for it, which a
    /// cancelled pick goes back to and a committed one is compared with.
    opened_value: String,
    pub(crate) color: color::ColorSession,
    pub(crate) date: calendar::DateSession,
}

impl InputPicker {
    /// The popup node.
    pub fn host(&self) -> Entity {
        self.host
    }

    /// The input whose `::-acacia-picker` the popup is, open or closed.
    pub(crate) fn styled_for(&self) -> Option<Entity> {
        self.styled_for
    }

    /// The input the popup is open for.
    pub fn owner(&self) -> Option<Entity> {
        self.owner
    }

    /// The nodes of `section`, in the order it made them, or none before it
    /// is made.
    pub fn section(&self, section: PickerSection) -> &[Entity] {
        self.sections
            .iter()
            .find(|(made, _)| *made == section)
            .map_or(&[], |(_, nodes)| nodes.as_slice())
    }
}

/// Whether `input` is a control this popup picks for.
pub fn picks_for(view: UITreeView<'_, '_>, input: Entity) -> bool {
    matches!(
        control_kind(view, input),
        Some(ControlKind::Color | ControlKind::DateTime)
    )
}

/// The value of `input`, an input this popup picks for.
pub fn value<'a>(view: UITreeView<'a, '_>, input: Entity) -> &'a str {
    view.value(input, color::VALUE).unwrap_or_default()
}

/// Write `text` as `input`'s value from a script, sanitized as the input
/// sanitizes what it is given, reporting whether the value changed. An open
/// popup shows the value written.
pub fn set_value(world: &mut World, state: &mut MountedUIInstance, input: Entity, text: &str) -> bool {
    let changed = write_value(world, state, input, text);
    if changed {
        let open_kind = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            is_open_for(view, input).then(|| control_kind(view, input)).flatten()
        };
        match open_kind {
            Some(ControlKind::Color) => color::picker_opened(world, state, input),
            Some(ControlKind::DateTime) => calendar::picker_opened(world, state, input),
            _ => {}
        }
    }
    changed
}

/// What a write of `value` to `input`'s `name` stores instead, when `input`
/// is an input this popup picks for being given a value: the value its type
/// sanitizes it to.
pub(crate) fn sanitize_write(view: UITreeView<'_, '_>, input: Entity, name: &str, value: &str) -> Option<String> {
    color::sanitize_write(view, input, name, value).or_else(|| date_time::sanitize_write(view, input, name, value))
}

/// Bring `input`'s value and face up to date after `name` was written, or
/// taken away when `cleared`. A value written to a color input was already
/// sanitized on its way in.
pub(crate) fn attribute_written(
    world: &mut World,
    state: &mut MountedUIInstance,
    input: Entity,
    name: &str,
    cleared: bool,
) {
    if cleared || name != color::VALUE {
        color::mode_changed(world, state, input, name);
    }
    date_field::attribute_changed(world, state, input, name);
    file::attribute_changed(world, state, input, name);
}

/// Bring every picking input's value to what its type sanitizes it to, and
/// show each date-like and file input's face.
pub(crate) fn initialize(world: &mut World, state: &mut MountedUIInstance) {
    for input in collect_pre_order(world, state.root()) {
        initialize_one(world, state, input);
    }
}

/// Bring `input`'s value, when it picks with this popup, to what its type
/// sanitizes it to, and show its face; a file input shows that it holds no
/// files yet.
pub(crate) fn initialize_one(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let kind = {
        let views = UIWorldViews::new(world);
        control_kind(views.tree(state), input)
    };
    match kind {
        Some(ControlKind::Color) => color::initialize_one(world, state, input),
        Some(ControlKind::DateTime) => date_field::initialize_one(world, state, input),
        _ => file::initialize_one(world, state, input),
    }
}

/// Put `input` back as a form reset does (HTML §4.10.5.1.18 and the reset
/// algorithm of each type): a file input holds no files, and a color or
/// date-like input takes its written `value` again, sanitized. Reports
/// whether it changed.
pub(crate) fn reset(world: &mut World, state: &mut MountedUIInstance, input: Entity) -> bool {
    let is_file = {
        let views = UIWorldViews::new(world);
        file::is_file(views.tree(state), input)
    };
    if is_file {
        return file::choose(world, state, input, Vec::new());
    }
    let written = world
        .get::<UIElement>(input)
        .and_then(|el| el.authored_attribute(color::VALUE).map(str::to_owned))
        .unwrap_or_default();
    set_value(world, state, input, &written)
}

/// The input the popup is open for, if it is open.
pub fn open_owner(state: &MountedUIInstance) -> Option<Entity> {
    let picker = state.input_picker.as_ref()?;
    picker.owner.filter(|_| state.popups.is_open(picker.host))
}

/// Whether the popup is open for `input`.
pub fn is_open_for(view: UITreeView<'_, '_>, input: Entity) -> bool {
    view.popups
        .iter()
        .any(|open| view.is_picker_node(open.node) && open.anchor == UIPopupAnchor::Element(input))
}

/// The picker node at or above `node` that names its part, with the part.
pub fn part_at<'a>(view: UITreeView<'a, '_>, node: Entity) -> Option<(Entity, &'a str)> {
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
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    input: Entity,
    modifiers: UIActionModifiers,
) -> bool {
    let (can_open, opened_value, wanted, is_color) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let can_open = picks_for(view, input) && !view.is_disabled(input) && !is_open_for(view, input);
        let opened_value = view.value(input, color::VALUE).unwrap_or_default().to_owned();
        let wanted: &'static [PickerSection] = match DateKind::of(view, input) {
            Some(kind) => calendar::sections(kind),
            None => &[PickerSection::Color],
        };
        let is_color = control_kind(view, input) == Some(ControlKind::Color);
        (can_open, opened_value, wanted, is_color)
    };
    if !can_open {
        return false;
    }
    if let Some(host) = state.input_picker.as_ref().map(InputPicker::host)
        && state.popups.is_open(host)
    {
        crate::systems::popup::close(
            world,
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
            let host = state.push_picker_node(world, None, "picker");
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
    {
        let picker = state.input_picker.as_mut().expect("the picker was just made");
        picker.owner = Some(input);
        picker.styled_for = Some(input);
        picker.opened_value = opened_value;
    }
    for &section in wanted {
        ensure_section(world, state, section);
    }
    let sections: Vec<(PickerSection, Entity)> = state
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
        state.set_picker_shown(world, node, wanted.contains(&section));
    }
    if is_color {
        color::picker_opened(world, state, input);
    } else {
        calendar::picker_opened(world, state, input);
    }
    state.restyle_picker(world, host);
    let mut opening = PopupOpening::authored(world, state, host, UIPopupReason::Invoke);
    opening.anchor = UIPopupAnchor::Element(input);
    opening.within = Some(input);
    if !world.get::<UIComputedStyle>(host).is_some_and(|s| s.styled) {
        opening.placement = UIPopupPlacement {
            side: UIPopupSide::Bottom,
            alignment: UIPopupAlignment::Start,
            offset: UILengthPercentage::px(2.0),
        };
    }
    crate::systems::popup::open_as(world, state, stream, canvas, host, opening, modifiers)
}

/// Close the popup for whichever input it is open for, for `reason`.
pub fn close(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    reason: UIPopupReason,
    modifiers: UIActionModifiers,
) -> bool {
    let Some(host) = state.input_picker.as_ref().map(InputPicker::host) else {
        return false;
    };
    state.popups.is_open(host) && crate::systems::popup::close(world, state, stream, canvas, host, reason, modifiers)
}

/// What closing the popup does to the input it was open for. A color
/// input's picks are committed as the popup closes: a cancelled pick puts
/// back the value it opened with, and any other close commits what was
/// picked, which is `change` when it differs from that value. A date-like
/// input committed each pick as it was made.
/// `asked` is the popup the close was asked of, which went for `reason`;
/// the popup goes with it when it was opened from there.
#[allow(clippy::too_many_arguments)]
pub(crate) fn closed(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    asked: Entity,
    closed: &[Entity],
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
    let (current, is_color) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (
            view.value(input, color::VALUE).unwrap_or_default().to_owned(),
            control_kind(view, input) == Some(ControlKind::Color),
        )
    };
    if current == opened || !is_color {
        return;
    }
    if matches!(reason, UIPopupReason::Cancel | UIPopupReason::Escape) {
        if write_value(world, state, input, &opened) {
            push_value_event(
                world,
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
            world,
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
pub(crate) fn write_value(world: &mut World, state: &mut MountedUIInstance, input: Entity, value: &str) -> bool {
    if !world.is_alive(input) {
        return false;
    }
    let changed = state.set_value_slot(world, input, color::VALUE, value);
    if changed {
        state.mark_dirty_slot(world, input, acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
    }
    changed
}

/// Publish `input`'s value as `key`: `input` while the user picks, `change`
/// once the pick is committed.
pub fn push_value_event(
    world: &World,
    stream: Option<&mut UIActionSink<'_>>,
    state: &MountedUIInstance,
    canvas: Entity,
    input: Entity,
    key: UIEventKey,
    modifiers: UIActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let value = state.value_at(world, input, color::VALUE).unwrap_or_default();
    let Some(text) = stream.push_text(&value) else {
        return;
    };
    crate::systems::push_ui_event(
        world,
        state,
        Some(stream),
        canvas,
        UIActionSource::new(world, state, input),
        state.target_window,
        key,
        modifiers,
        UIActionPayloadData::Value(UIValue::text(text)),
    );
}

/// Make `section` in the popup the first time an input needs it.
fn ensure_section(world: &mut World, state: &mut MountedUIInstance, section: PickerSection) {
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
    let root = state.push_picker_node(world, Some(host), section.part());
    let mut nodes = vec![root];
    match section {
        PickerSection::Color => color::build_section(world, state, root, &mut nodes),
        PickerSection::Calendar | PickerSection::Months | PickerSection::Clock => {
            calendar::build(world, state, section, root, &mut nodes);
        }
    }
    if let Some(picker) = state.input_picker.as_mut() {
        picker.sections.push((section, nodes));
    }
}
