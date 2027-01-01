//! The face of a date-like input: its value shown in segments, as browsers
//! draw these inputs, rather than as free text.
//!
//! The segments come in ISO order (`yyyy-mm-dd`, `yyyy-mm`, `yyyy-Www`,
//! `hh:mm`, `yyyy-mm-dd hh:mm`), since the engine has no locale formatting
//! data, and a time shows seconds and milliseconds when its step or its
//! value needs them. A segment the user has not filled shows what belongs
//! there. The keyboard edits one segment at a time: the arrows move between
//! segments and step the one that has focus, digits fill it, and Backspace
//! empties it. The value is the string the segments make once every one is
//! filled with a date that exists, and the empty string until then, so the
//! value is always valid or empty. The face is the input's own run, and the
//! segment being edited is drawn with the selection fill.

use std::ops::Range;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_style::{GeneratedContent, PseudoElement};

use super::date_time::{self, DateKind, DateRange};
use super::{SELECTION_FILL, TextInputPaintState, fill_rect, paint_color, text_origin_x};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::geometry_cache::NodeGeometry;
use crate::mounted::MountedUIInstance;

/// One part of a date-like value that is edited on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    Year,
    Month,
    Day,
    Week,
    Hour,
    Minute,
    Second,
    Millisecond,
}

impl Segment {
    /// The values the segment may hold.
    pub fn range(self) -> (u32, u32) {
        match self {
            Self::Year => (1, date_time::MAX_YEAR as u32),
            Self::Month => (1, 12),
            Self::Day => (1, 31),
            Self::Week => (1, 53),
            Self::Hour => (0, 23),
            Self::Minute | Self::Second => (0, 59),
            Self::Millisecond => (0, 999),
        }
    }

    /// The digits the segment is shown with, and how many typed digits fill
    /// it.
    fn digits(self) -> usize {
        match self {
            Self::Year => 4,
            Self::Millisecond => 3,
            _ => 2,
        }
    }

    /// What the segment shows while it holds nothing.
    fn placeholder(self) -> &'static str {
        match self {
            Self::Year => "yyyy",
            Self::Month => "mm",
            Self::Day => "dd",
            Self::Week => "ww",
            Self::Hour | Self::Minute | Self::Second => "--",
            Self::Millisecond => "---",
        }
    }

    /// What stands between the segment before and this one.
    fn separator(self) -> &'static str {
        match self {
            Self::Week => "-W",
            Self::Hour => " ",
            Self::Minute | Self::Second => ":",
            Self::Millisecond => ".",
            Self::Year | Self::Month | Self::Day => "-",
        }
    }
}

/// What a date-like input's face holds: each segment and what it holds, the
/// segment the keyboard edits, and how many digits were typed into it since
/// it took focus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DateField {
    segments: Vec<(Segment, Option<u32>)>,
    active: usize,
    typed: u8,
}

impl DateField {
    /// The field of an input of `kind` holding `value`, showing seconds and
    /// milliseconds as `precision` says.
    fn new(kind: DateKind, value: &str, precision: (bool, bool)) -> Self {
        let mut segments: Vec<(Segment, Option<u32>)> = Vec::new();
        let number = kind.parse(value);
        if kind.has_date() {
            let days = number.map(|number| (number as i64).div_euclid(date_time::DAY_MS));
            match kind {
                DateKind::Month => {
                    let months = number.map(|number| number as i64);
                    segments.push((Segment::Year, months.map(|m| (1970 + m.div_euclid(12)) as u32)));
                    segments.push((Segment::Month, months.map(|m| (m.rem_euclid(12) + 1) as u32)));
                }
                DateKind::Week => {
                    let week = days.map(date_time::iso_week);
                    segments.push((Segment::Year, week.map(|(year, _)| year as u32)));
                    segments.push((Segment::Week, week.map(|(_, week)| week)));
                }
                _ => {
                    let civil = days.map(date_time::civil_from_days);
                    segments.push((Segment::Year, civil.map(|(year, _, _)| year as u32)));
                    segments.push((Segment::Month, civil.map(|(_, month, _)| month)));
                    segments.push((Segment::Day, civil.map(|(_, _, day)| day)));
                }
            }
        }
        if kind.has_time() {
            let ms = number.map(|number| (number as i64).rem_euclid(date_time::DAY_MS));
            segments.push((Segment::Hour, ms.map(|ms| (ms / 3_600_000) as u32)));
            segments.push((Segment::Minute, ms.map(|ms| (ms / 60_000 % 60) as u32)));
            let (seconds, millis) = precision;
            if seconds || millis {
                segments.push((Segment::Second, ms.map(|ms| (ms / 1000 % 60) as u32)));
            }
            if millis {
                segments.push((Segment::Millisecond, ms.map(|ms| (ms % 1000) as u32)));
            }
        }
        Self {
            segments,
            active: 0,
            typed: 0,
        }
    }

    /// The segments, each with what it holds.
    pub fn segments(&self) -> &[(Segment, Option<u32>)] {
        &self.segments
    }

    /// The position of the segment the keyboard edits.
    pub fn active(&self) -> usize {
        self.active
    }

    fn held(&self, segment: Segment) -> Option<u32> {
        self.segments
            .iter()
            .find(|(held, _)| *held == segment)
            .and_then(|(_, value)| *value)
    }

    /// The value the segments make for an input of `kind`: the string the
    /// filled segments name when it is a valid one, else the empty string.
    pub fn value(&self, kind: DateKind) -> String {
        if self.segments.iter().any(|(_, value)| value.is_none()) {
            return String::new();
        }
        let held = |segment| self.held(segment).unwrap_or(0);
        let year = i64::from(held(Segment::Year));
        let date = || format!("{year:04}-{:02}-{:02}", held(Segment::Month), held(Segment::Day));
        let time = || {
            let ms = i64::from(held(Segment::Hour)) * 3_600_000
                + i64::from(held(Segment::Minute)) * 60_000
                + i64::from(held(Segment::Second)) * 1000
                + i64::from(held(Segment::Millisecond));
            date_time::format_time(ms)
        };
        let text = match kind {
            DateKind::Date => date(),
            DateKind::Month => format!("{year:04}-{:02}", held(Segment::Month)),
            DateKind::Week => format!("{year:04}-W{:02}", held(Segment::Week)),
            DateKind::Time => time(),
            DateKind::DateTimeLocal => format!("{}T{}", date(), time()),
        };
        if kind.parse(&text).is_some() {
            text
        } else {
            String::new()
        }
    }

    /// The face: every segment, or what belongs there, between its
    /// separators, with the bytes each segment takes.
    pub fn face(&self) -> (String, Vec<Range<usize>>) {
        let mut text = String::new();
        let mut ranges = Vec::with_capacity(self.segments.len());
        for (position, (segment, value)) in self.segments.iter().enumerate() {
            if position > 0 {
                text.push_str(segment.separator());
            }
            let start = text.len();
            match value {
                Some(value) => text.push_str(&format!("{value:0width$}", width = segment.digits())),
                None => text.push_str(segment.placeholder()),
            }
            ranges.push(start..text.len());
        }
        (text, ranges)
    }

    /// Move focus `by` segments, staying within the field. Answers whether
    /// it moved.
    pub fn move_active(&mut self, by: isize) -> bool {
        let next = self
            .active
            .saturating_add_signed(by)
            .min(self.segments.len().saturating_sub(1));
        let moved = next != self.active;
        self.active = next;
        self.typed = 0;
        moved
    }

    /// Step the focused segment `by` values, wrapping around its range. An
    /// empty segment starts at `start` when it holds one, else at the end of
    /// its range it is stepped towards.
    pub fn step(&mut self, by: i32, start: Option<u32>) {
        let Some((segment, value)) = self.segments.get_mut(self.active) else {
            return;
        };
        let (min, max) = segment.range();
        let next = match *value {
            Some(current) => {
                let span = i64::from(max - min) + 1;
                (i64::from(current) - i64::from(min) + i64::from(by)).rem_euclid(span) + i64::from(min)
            }
            None => i64::from(start.unwrap_or(if by >= 0 { min } else { max })),
        };
        *value = Some(next as u32);
        self.typed = 0;
    }

    /// Type `digit` into the focused segment. Each digit is appended to the
    /// ones typed before; once the segment holds its digits, or no further
    /// digit could keep it in range, focus moves on to the next segment.
    pub fn type_digit(&mut self, digit: u32) {
        let Some((segment, value)) = self.segments.get_mut(self.active) else {
            return;
        };
        let (_, max) = segment.range();
        let typed = match (*value, self.typed) {
            (Some(current), typed) if typed > 0 && current * 10 + digit <= max => current * 10 + digit,
            _ => {
                self.typed = 0;
                digit
            }
        };
        *value = Some(typed);
        self.typed += 1;
        if usize::from(self.typed) >= segment.digits() || typed * 10 > max {
            let (min, _) = segment.range();
            *value = Some(typed.max(min));
            self.move_active(1);
        }
    }

    /// Empty the focused segment.
    pub fn clear(&mut self) {
        if let Some((_, value)) = self.segments.get_mut(self.active) {
            *value = None;
        }
        self.typed = 0;
    }
}

/// Whether `input`'s time shows seconds and milliseconds: when its step is
/// finer than a minute or a second, or `step="any"` lets any time through,
/// and when its value already has them.
pub fn precision(view: UITreeView<'_, '_>, input: Entity, kind: DateKind) -> (bool, bool) {
    if !kind.has_time() {
        return (false, false);
    }
    let step = DateRange::of(view, input, kind).step;
    let ms = kind
        .parse(date_time::value(view, input))
        .map_or(0, |number| (number as i64).rem_euclid(date_time::DAY_MS));
    let seconds = step.is_none_or(|step| step % 60_000.0 != 0.0) || ms % 60_000 != 0;
    let millis = step.is_none_or(|step| step % 1000.0 != 0.0) || ms % 1000 != 0;
    (seconds, millis)
}

/// The field `input` shows, when it is a date-like input.
pub fn field<'a>(view: UITreeView<'a, '_>, input: Entity) -> Option<&'a DateField> {
    view.date_field(input)
}

/// The bytes of `input`'s face the focused segment takes.
pub fn active_range(view: UITreeView<'_, '_>, input: Entity) -> Option<Range<usize>> {
    let field = view.date_field(input)?;
    field.face().1.get(field.active).cloned()
}

/// Bring `input`'s face to its value, when it is a date-like input: a value
/// the segments did not make lays the segments out again, as does a change
/// to what the time shows. An input that is no longer date-like lets its
/// face go.
pub(crate) fn sync(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let next = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        match DateKind::of(view, input) {
            None => view.date_field(input).is_some().then_some(None),
            Some(kind) => {
                let value = date_time::value(view, input);
                let precision = precision(view, input, kind);
                let fresh = DateField::new(kind, value, precision);
                let field = match view.date_field(input) {
                    Some(field)
                        if field.value(kind) == value
                            && field
                                .segments
                                .iter()
                                .map(|(segment, _)| *segment)
                                .eq(fresh.segments.iter().map(|(s, _)| *s)) =>
                    {
                        field.clone()
                    }
                    _ => fresh,
                };
                Some(Some(field))
            }
        }
    };
    match next {
        Some(None) => {
            state.set_date_field(world, input, None);
            state.set_runtime_text_slot(world, input, None);
        }
        Some(Some(field)) => show(world, state, input, field),
        None => {}
    }
}

/// Hold `field` as `input`'s and show its face.
fn show(world: &mut World, state: &mut MountedUIInstance, input: Entity, field: DateField) {
    let (face, _) = field.face();
    state.set_date_field(world, input, Some(field));
    state.set_runtime_text_slot(world, input, Some(&face));
    state.mark_dirty_slot(world, input, acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
}

/// Sanitize `input`'s value and show its face, when it is a date-like input.
pub(crate) fn initialize_one(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let sanitized = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        DateKind::of(view, input).and_then(|kind| {
            let current = date_time::value(view, input);
            let sanitized = kind.sanitize(current);
            (sanitized != current).then_some(sanitized)
        })
    };
    if let Some(sanitized) = sanitized {
        state.set_value_slot(world, input, date_time::VALUE, &sanitized);
    }
    sync(world, state, input);
}

/// Show `input`'s face again after `name` changed what it holds or shows.
pub(crate) fn attribute_changed(world: &mut World, state: &mut MountedUIInstance, input: Entity, name: &str) {
    if !matches!(name, date_time::VALUE | date_time::STEP | "type") {
        return;
    }
    let active = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        DateKind::of(view, input).is_some() || view.date_field(input).is_some()
    };
    if active {
        initialize_one(world, state, input);
    }
}

/// Edit `input`'s field with `edit`, then show it and write the value its
/// segments make. Answers whether the value changed.
pub fn edit(
    world: &mut World,
    state: &mut MountedUIInstance,
    input: Entity,
    edit: impl FnOnce(&mut DateField),
) -> bool {
    let Some((kind, mut field)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        DateKind::of(view, input).and_then(|kind| Some((kind, view.date_field(input)?.clone())))
    }) else {
        return false;
    };
    edit(&mut field);
    let value = field.value(kind);
    show(world, state, input, field);
    super::picker::write_value(world, state, input, &value)
}

/// What an empty segment of `input` starts at when it is stepped: the year,
/// month or day of today, where the engine knows it.
pub fn step_start(view: UITreeView<'_, '_>, input: Entity) -> Option<u32> {
    let field = view.date_field(input)?;
    let (segment, _) = field.segments.get(field.active)?;
    let (year, month, day) = date_time::civil_from_days(today()?);
    match segment {
        Segment::Year => Some(year as u32),
        Segment::Month => Some(month),
        Segment::Day => Some(day),
        Segment::Week => Some(date_time::iso_week(date_time::days_from_civil(year, month, day)).1),
        _ => None,
    }
}

/// Today, as days since 1970-01-01 in UTC, read from the system clock. A web
/// build has no system clock the standard library can read, so there the
/// engine does not know today.
pub fn today() -> Option<i64> {
    #[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        Some((now.as_secs() / 86_400) as i64)
    }
    #[cfg(all(target_family = "wasm", target_os = "unknown"))]
    {
        None
    }
}

/// Draw a focused date-like input's focused segment with the selection fill,
/// and its `::picker-icon`, a calendar at its end.
pub fn append_parts(
    geo: &mut NodeGeometry,
    view: UITreeView<'_, '_>,
    input: Entity,
    layout: &Rect,
    text_layout: &Rect,
    text_input: &TextInputPaintState<'_>,
    opacity: f32,
) {
    let style = view.style(input);
    if text_input.focused
        && let (Some(range), Some(shaped), Some(text)) =
            (active_range(view, input), text_input.display_shaped, view.text(input))
    {
        let highlight = view
            .style_component(input)
            .and_then(|s| s.selection_style)
            .and_then(|selection| selection.background)
            .map_or(SELECTION_FILL, |fill| [fill.r(), fill.g(), fill.b(), fill.a()]);
        for rect in shaped.selection_rects(text, range) {
            geo.control_rects.push(fill_rect(
                text_origin_x(text_layout, style.text_align, shaped, rect.y()) + rect.x(),
                text_layout.y() + rect.y(),
                rect.width(),
                rect.height(),
                paint_color(highlight, opacity),
            ));
        }
    }
    let icon = view.part_style(input, PseudoElement::PickerIcon).unwrap_or(style);
    if matches!(icon.content, GeneratedContent::None) {
        return;
    }
    let color = paint_color(
        [icon.color.r(), icon.color.g(), icon.color.b(), icon.color.a()],
        opacity,
    );
    let (size, right) = (10.0_f32, layout.x() + layout.width() - 6.0);
    let (left, top) = (right - size, layout.y() + ((layout.height() - size) * 0.5).round());
    // A calendar: its outline, the bar across its top and the two rings it
    // hangs from.
    for (x, y, width, height) in [
        (left, top + 1.0, size, 1.0),
        (left, top + 2.0, size, 2.0),
        (left, top + size - 1.0, size, 1.0),
        (left, top + 1.0, 1.0, size - 1.0),
        (right - 1.0, top + 1.0, 1.0, size - 1.0),
        (left + 2.0, top, 1.0, 2.0),
        (right - 3.0, top, 1.0, 2.0),
    ] {
        geo.control_rects.push(fill_rect(x, y, width, height, color));
    }
}
