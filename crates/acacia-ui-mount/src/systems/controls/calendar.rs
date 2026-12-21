//! What a date-like input's picker holds: a calendar of a month for `date`,
//! `week` and `datetime-local`, a grid of a year's months for `month`, and
//! grids of hours, minutes and seconds for `time` and `datetime-local`.
//!
//! The calendar starts its weeks on Monday and numbers them as ISO does, as
//! the `week` type does; month and weekday names are English, the language
//! of the engine's other default labels. A day, week, month or time the
//! input's `min`, `max` or `step` do not allow is shown disabled and cannot
//! be picked. Picking a day, week or month writes it and closes the picker;
//! picking a time writes it and leaves the picker open for the next part of
//! it. Each pick that changes the value is an `input` and a `change`, as
//! browsers fire them for these inputs.

use acacia_core::Entity;
use acacia_ecs::World;

use super::date_time::{self, DAY_MS, DateKind, DateRange};
use super::picker::{self, PickerSection};
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAY_NAMES: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

const HOUR_MS: i64 = 3_600_000;
const MINUTE_MS: i64 = 60_000;

/// The attribute a pickable cell names its value in.
const DATA_VALUE: &str = "data-value";
/// The attribute a navigation button names the months it moves by in.
const DATA_STEP: &str = "data-step";

// Where `build` puts the nodes `sync` writes, counted from each section's
// root. The calendar and the month grid both start with a header holding
// the previous button, the title and the next button; the calendar's grid
// then holds the week column's heading and the seven weekdays before six
// rows of a week number and seven days. The time section holds the hour,
// minute and second grids, each followed by its cells.
const TITLE: usize = 3;
const GRID: usize = 5;
const ROWS: usize = 14;
const MONTHS: usize = 6;
const HOURS: usize = 1;
const MINUTES: usize = 26;
const SECONDS: usize = 87;

/// One column of the time grids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeUnit {
    #[default]
    Hour,
    Minute,
    Second,
}

impl TimeUnit {
    fn ms(self) -> i64 {
        match self {
            Self::Hour => HOUR_MS,
            Self::Minute => MINUTE_MS,
            Self::Second => 1000,
        }
    }

    fn count(self) -> i64 {
        match self {
            Self::Hour => 24,
            Self::Minute | Self::Second => 60,
        }
    }

    fn part(self) -> &'static str {
        match self {
            Self::Hour => "hours",
            Self::Minute => "minutes",
            Self::Second => "seconds",
        }
    }
}

/// What the picker shows for a date-like input: the month the calendar
/// shows, or the year the month grid shows, as months since 1970-01; the
/// day, or month, the keyboard is on; and the time column the keyboard
/// steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateSession {
    pub shown_month: i64,
    pub active: i64,
    pub unit: TimeUnit,
}

/// One keyboard move through a date-like input's picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarMove {
    /// Move the active day, or month, by this many.
    Cells(i64),
    /// Move the active day by this many rows of the grid.
    Rows(i64),
    /// Show the month, or year, this many away.
    Pages(i64),
    /// Step the active time column by this many of its units.
    Time(i64),
    /// Make the time column this many to the side active.
    Unit(i64),
}

/// What a click in the picker did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarClick {
    /// Nothing that can be picked was clicked.
    Nothing,
    /// Another month or year was shown.
    Shown,
    /// A value was picked, which `changed` the input's value; `close` says
    /// whether the pick is all of it, so the picker closes.
    Picked { changed: bool, close: bool },
}

/// The sections an input of `kind` picks with.
pub(crate) fn sections(kind: DateKind) -> &'static [PickerSection] {
    match kind {
        DateKind::Date | DateKind::Week => &[PickerSection::Calendar],
        DateKind::Month => &[PickerSection::Months],
        DateKind::Time => &[PickerSection::Clock],
        DateKind::DateTimeLocal => &[PickerSection::Calendar, PickerSection::Clock],
    }
}

/// Make `section` under `root`, appending its nodes to `nodes`.
pub(crate) fn build(
    world: &mut World,
    state: &mut MountedUIInstance,
    section: PickerSection,
    root: Entity,
    nodes: &mut Vec<Entity>,
) {
    match section {
        PickerSection::Calendar | PickerSection::Months => {
            let header = state.push_picker_node(world, Some(root), "header");
            let prev = state.push_picker_node(world, Some(header), "nav");
            let title = state.push_picker_node(world, Some(header), "title");
            let next = state.push_picker_node(world, Some(header), "nav");
            state.set_picker_text(world, prev, "\u{2039}");
            state.set_picker_text(world, next, "\u{203a}");
            state.set_picker_attribute(world, prev, DATA_STEP, Some("-1"));
            state.set_picker_attribute(world, next, DATA_STEP, Some("1"));
            nodes.extend([header, prev, title, next]);
            if section == PickerSection::Months {
                let grid = state.push_picker_node(world, Some(root), "month-grid");
                nodes.push(grid);
                for _ in 0..12 {
                    nodes.push(state.push_picker_node(world, Some(grid), "month"));
                }
                return;
            }
            let grid = state.push_picker_node(world, Some(root), "grid");
            let week_head = state.push_picker_node(world, Some(grid), "week");
            state.set_picker_text(world, week_head, "Wk");
            nodes.extend([grid, week_head]);
            for name in WEEKDAY_NAMES {
                let weekday = state.push_picker_node(world, Some(grid), "weekday");
                state.set_picker_text(world, weekday, name);
                nodes.push(weekday);
            }
            for _ in 0..6 {
                nodes.push(state.push_picker_node(world, Some(grid), "week"));
                for _ in 0..7 {
                    nodes.push(state.push_picker_node(world, Some(grid), "day"));
                }
            }
        }
        PickerSection::Clock => {
            for unit in [TimeUnit::Hour, TimeUnit::Minute, TimeUnit::Second] {
                let column = state.push_picker_node(world, Some(root), unit.part());
                nodes.push(column);
                for at in 0..unit.count() {
                    let cell = state.push_picker_node(world, Some(column), "time-cell");
                    state.set_picker_text(world, cell, &format!("{at:02}"));
                    state.set_picker_attribute(world, cell, DATA_VALUE, Some(&at.to_string()));
                    nodes.push(cell);
                }
            }
        }
        PickerSection::Color => {}
    }
}

/// Read `input`'s value into the picker as it opens for it: the calendar
/// shows the month of its date, else of today, else of `min`.
pub(crate) fn picker_opened(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let Some(session) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let kind = DateKind::of(view, input);
        kind.map(|kind| {
            let range = DateRange::of(view, input, kind);
            let number = kind.parse(date_time::value(view, input));
            let today = super::date_field::today();
            if kind == DateKind::Month {
                let today_month = today.map(|days| {
                    let (year, month, _) = date_time::civil_from_days(days);
                    (year - 1970) * 12 + i64::from(month) - 1
                });
                let active = number
                    .map(|months| months as i64)
                    .or(today_month)
                    .or(range.min.map(|min| min as i64))
                    .unwrap_or(0);
                DateSession {
                    shown_month: active - active.rem_euclid(12),
                    active,
                    unit: TimeUnit::Hour,
                }
            } else {
                let active = number
                    .map(|ms| (ms as i64).div_euclid(DAY_MS))
                    .or(today)
                    .or(range.min.map(|min| (min as i64).div_euclid(DAY_MS)))
                    .unwrap_or(0);
                DateSession {
                    shown_month: month_of(active),
                    active,
                    unit: TimeUnit::Hour,
                }
            }
        })
    }) else {
        return;
    };
    if let Some(picker) = state.input_picker.as_mut() {
        picker.date = session;
    }
    sync(world, state, input);
}

/// The month, as months since 1970-01, that the day `days` after 1970-01-01
/// is in.
fn month_of(days: i64) -> i64 {
    let (year, month, _) = date_time::civil_from_days(days);
    (year - 1970) * 12 + i64::from(month) - 1
}

/// The first day of the month `months` after 1970-01, as days since
/// 1970-01-01, with its year and month.
fn month_start(months: i64) -> (i64, i64, u32) {
    let (year, month) = (1970 + months.div_euclid(12), (months.rem_euclid(12) + 1) as u32);
    (date_time::days_from_civil(year, month, 1), year, month)
}

/// Show `input`'s value and what it allows in the sections it picks with.
pub(crate) fn sync(world: &mut World, state: &mut MountedUIInstance, input: Entity) {
    let Some((kind, range, number, shows_seconds)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        DateKind::of(view, input).map(|kind| {
            let range = DateRange::of(view, input, kind);
            let number = kind.parse(date_time::value(view, input));
            let shows_seconds = super::date_field::precision(view, input, kind).0;
            (kind, range, number, shows_seconds)
        })
    }) else {
        return;
    };
    let Some(picker) = state.input_picker.as_ref() else {
        return;
    };
    let session = picker.date;
    let calendar = picker.section(PickerSection::Calendar).to_vec();
    let months = picker.section(PickerSection::Months).to_vec();
    let clock = picker.section(PickerSection::Clock).to_vec();
    let sections = sections(kind);
    if sections.contains(&PickerSection::Calendar) && calendar.len() > ROWS {
        sync_calendar(world, state, &calendar, kind, &range, number, session);
    }
    if sections.contains(&PickerSection::Months) && months.len() > MONTHS {
        sync_months(world, state, &months, &range, number, session);
    }
    if sections.contains(&PickerSection::Clock) && clock.len() > SECONDS {
        sync_clock(world, state, &clock, kind, &range, number, session, shows_seconds);
    }
}

/// A `data-` attribute that is there or not.
fn flag(on: bool) -> Option<&'static str> {
    on.then_some("")
}

/// An `aria-` state that is `true` or not there.
fn aria(on: bool) -> Option<&'static str> {
    on.then_some("true")
}

fn sync_calendar(
    world: &mut World,
    state: &mut MountedUIInstance,
    nodes: &[Entity],
    kind: DateKind,
    range: &DateRange,
    number: Option<f64>,
    session: DateSession,
) {
    let (first, year, month) = month_start(session.shown_month);
    state.set_picker_text(
        world,
        nodes[TITLE],
        &format!("{} {year}", MONTH_NAMES[month as usize - 1]),
    );
    state.set_picker_attribute(world, nodes[GRID], "data-weeks", flag(kind == DateKind::Week));
    let value_day = number.map(|ms| (ms as i64).div_euclid(DAY_MS));
    let start = first - i64::from(date_time::weekday(first));
    for row in 0..6 {
        let monday = start + row * 7;
        let base = ROWS + row as usize * 8;
        let week_picked = kind == DateKind::Week && value_day == Some(monday);
        let week = nodes[base];
        state.set_picker_text(world, week, &date_time::iso_week(monday).1.to_string());
        state.set_picker_attribute(world, week, "aria-selected", aria(week_picked));
        for column in 0..7 {
            let day = monday + column;
            let cell = nodes[base + 1 + column as usize];
            let (_, day_month, day_of_month) = date_time::civil_from_days(day);
            let start_ms = (day * DAY_MS) as f64;
            let allowed = match kind {
                DateKind::Week => range.allows((monday * DAY_MS) as f64),
                DateKind::DateTimeLocal => {
                    let end_ms = ((day + 1) * DAY_MS) as f64;
                    range.min.is_none_or(|min| end_ms > min) && range.max.is_none_or(|max| start_ms <= max)
                }
                _ => range.allows(start_ms),
            };
            let picked = match kind {
                DateKind::Week => week_picked,
                _ => value_day == Some(day),
            };
            let value = date_time::DateKind::Date.format(start_ms).unwrap_or_default();
            state.set_picker_text(world, cell, &day_of_month.to_string());
            state.set_picker_attribute(world, cell, DATA_VALUE, Some(&value));
            state.set_picker_attribute(world, cell, "data-outside", flag(day_month != month));
            state.set_picker_attribute(world, cell, "aria-selected", aria(picked));
            state.set_picker_attribute(world, cell, "aria-disabled", aria(!allowed));
            state.set_picker_attribute(world, cell, "data-active", flag(day == session.active));
        }
    }
}

fn sync_months(
    world: &mut World,
    state: &mut MountedUIInstance,
    nodes: &[Entity],
    range: &DateRange,
    number: Option<f64>,
    session: DateSession,
) {
    let year = 1970 + session.shown_month.div_euclid(12);
    state.set_picker_text(world, nodes[TITLE], &year.to_string());
    for (index, name) in MONTH_NAMES.iter().enumerate() {
        let months = session.shown_month + index as i64;
        let cell = nodes[MONTHS + index];
        state.set_picker_text(world, cell, &name[..3]);
        state.set_picker_attribute(world, cell, DATA_VALUE, Some(&months.to_string()));
        state.set_picker_attribute(world, cell, "aria-selected", aria(number == Some(months as f64)));
        state.set_picker_attribute(world, cell, "aria-disabled", aria(!range.allows(months as f64)));
        state.set_picker_attribute(world, cell, "data-active", flag(months == session.active));
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_clock(
    world: &mut World,
    state: &mut MountedUIInstance,
    nodes: &[Entity],
    kind: DateKind,
    range: &DateRange,
    number: Option<f64>,
    session: DateSession,
    shows_seconds: bool,
) {
    let whole = number.map(|number| number as i64);
    let day_start = match kind {
        DateKind::DateTimeLocal => whole.map_or(session.active, |ms| ms.div_euclid(DAY_MS)) * DAY_MS,
        _ => 0,
    };
    let time = whole.map(|ms| ms.rem_euclid(DAY_MS));
    let held = time.unwrap_or(0);
    state.set_picker_shown(world, nodes[SECONDS], shows_seconds);
    for (unit, first) in [
        (TimeUnit::Hour, HOURS),
        (TimeUnit::Minute, MINUTES),
        (TimeUnit::Second, SECONDS),
    ] {
        let finer = match unit {
            TimeUnit::Hour => MINUTE_MS,
            TimeUnit::Minute | TimeUnit::Second => 1000,
        };
        let above = match unit {
            TimeUnit::Hour => 0,
            TimeUnit::Minute => held - held % HOUR_MS,
            TimeUnit::Second => held - held % MINUTE_MS,
        };
        let current = time.map(|ms| ms / unit.ms() % unit.count());
        for at in 0..unit.count() {
            let cell = nodes[first + 1 + at as usize];
            let from = (day_start + above + at * unit.ms()) as f64;
            let allowed = range.allows_any(from, from + unit.ms() as f64, finer as f64);
            state.set_picker_attribute(world, cell, "aria-selected", aria(current == Some(at)));
            state.set_picker_attribute(world, cell, "aria-disabled", aria(!allowed));
            state.set_picker_attribute(
                world,
                cell,
                "data-active",
                flag(session.unit == unit && current.unwrap_or(0) == at),
            );
        }
    }
}

/// Write `value` as the open picker's input's value from a pick.
fn pick(world: &mut World, state: &mut MountedUIInstance, input: Entity, value: &str) -> bool {
    let changed = picker::write_value(world, state, input, value);
    sync(world, state, input);
    changed
}

/// The value a pick of the day `day` makes for an input of `kind` holding
/// `number`: the day itself, its week, or the day at the time already held.
fn day_value(kind: DateKind, day: i64, number: Option<f64>) -> Option<String> {
    match kind {
        DateKind::Week => DateKind::Week.format((day * DAY_MS) as f64),
        DateKind::DateTimeLocal => {
            let time = number.map_or(0, |ms| (ms as i64).rem_euclid(DAY_MS));
            DateKind::DateTimeLocal.format((day * DAY_MS + time) as f64)
        }
        _ => DateKind::Date.format((day * DAY_MS) as f64),
    }
}

/// Take a click on `node` in the open picker.
pub fn click(world: &mut World, state: &mut MountedUIInstance, node: Entity) -> CalendarClick {
    let Some(input) = picker::open_owner(state) else {
        return CalendarClick::Nothing;
    };
    enum ClickAction {
        Nav(i64),
        Day {
            kind: DateKind,
            day: i64,
            number: Option<f64>,
        },
        Month(i64),
        Time {
            kind: DateKind,
            number: Option<f64>,
            unit: TimeUnit,
            at: i64,
        },
    }
    let Some(action) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (|| {
            let kind = DateKind::of(view, input)?;
            let (cell, part) = picker::part_at(view, node)?;
            if view.value(cell, "aria-disabled").is_some() {
                return None;
            }
            let data = view.value(cell, DATA_VALUE).unwrap_or_default();
            let number = kind.parse(date_time::value(view, input));
            match part {
                "nav" => {
                    let by: i64 = view
                        .value(cell, DATA_STEP)
                        .and_then(|step| step.parse().ok())
                        .unwrap_or(0);
                    Some(ClickAction::Nav(by))
                }
                "day" => {
                    let day = DateKind::Date.parse(data).map(|ms| (ms as i64).div_euclid(DAY_MS))?;
                    Some(ClickAction::Day { kind, day, number })
                }
                "month" => Some(ClickAction::Month(data.parse::<i64>().ok()?)),
                "time-cell" => {
                    let unit = match view.parent(cell).and_then(|column| view.value(column, picker::PART)) {
                        Some("hours") => TimeUnit::Hour,
                        Some("minutes") => TimeUnit::Minute,
                        Some("seconds") => TimeUnit::Second,
                        _ => return None,
                    };
                    let at = data.parse::<i64>().ok()?;
                    Some(ClickAction::Time { kind, number, unit, at })
                }
                _ => None,
            }
        })()
    }) else {
        return CalendarClick::Nothing;
    };
    match action {
        ClickAction::Nav(by) => {
            move_active(world, state, CalendarMove::Pages(by));
            CalendarClick::Shown
        }
        ClickAction::Day { kind, day, number } => {
            if let Some(picker) = state.input_picker.as_mut() {
                picker.date.active = day;
            }
            let value = day_value(kind, day, number).unwrap_or_default();
            CalendarClick::Picked {
                changed: pick(world, state, input, &value),
                close: kind != DateKind::DateTimeLocal,
            }
        }
        ClickAction::Month(months) => {
            if let Some(picker) = state.input_picker.as_mut() {
                picker.date.active = months;
            }
            let value = DateKind::Month.format(months as f64).unwrap_or_default();
            CalendarClick::Picked {
                changed: pick(world, state, input, &value),
                close: true,
            }
        }
        ClickAction::Time { kind, number, unit, at } => {
            if let Some(picker) = state.input_picker.as_mut() {
                picker.date.unit = unit;
            }
            let changed = set_time(world, state, input, kind, number, unit, at);
            CalendarClick::Picked { changed, close: false }
        }
    }
}

/// Write `input`'s time with `unit` set to `at`, keeping the rest of what it
/// holds; an empty value takes the rest from midnight of the day the
/// calendar is on.
fn set_time(
    world: &mut World,
    state: &mut MountedUIInstance,
    input: Entity,
    kind: DateKind,
    number: Option<f64>,
    unit: TimeUnit,
    at: i64,
) -> bool {
    let active_day = state.input_picker.as_ref().map_or(0, |picker| picker.date.active);
    let whole = number.map_or(
        match kind {
            DateKind::DateTimeLocal => active_day * DAY_MS,
            _ => 0,
        },
        |number| number as i64,
    );
    let time = whole.rem_euclid(DAY_MS);
    let current = time / unit.ms() % unit.count();
    let next = whole + (at - current) * unit.ms();
    let value = kind.format(next as f64).unwrap_or_default();
    pick(world, state, input, &value)
}

/// Move the keyboard through the open picker. Answers whether the input's
/// value changed, which only a time step does.
pub fn move_active(world: &mut World, state: &mut MountedUIInstance, by: CalendarMove) -> bool {
    let Some(input) = picker::open_owner(state) else {
        return false;
    };
    let Some((kind, number, has_seconds)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        DateKind::of(view, input).map(|kind| {
            let number = kind.parse(date_time::value(view, input));
            let has_seconds = super::date_field::precision(view, input, kind).0;
            (kind, number, has_seconds)
        })
    }) else {
        return false;
    };
    let Some(mut session) = state.input_picker.as_ref().map(|picker| picker.date) else {
        return false;
    };
    let rows = if kind == DateKind::Month { 3 } else { 7 };
    match by {
        CalendarMove::Cells(by) => session.active += by,
        CalendarMove::Rows(by) => session.active += by * rows,
        CalendarMove::Pages(by) if kind == DateKind::Month => {
            session.shown_month += by * 12;
            session.active += by * 12;
        }
        CalendarMove::Pages(by) => {
            let (year, month, day) = date_time::civil_from_days(session.active);
            let months = (year - 1970) * 12 + i64::from(month) - 1 + by;
            let (first, year, month) = month_start(months);
            session.active = first + i64::from(day.min(date_time::days_in_month(year, month))) - 1;
            session.shown_month = months;
        }
        CalendarMove::Unit(by) => {
            let units = [TimeUnit::Hour, TimeUnit::Minute, TimeUnit::Second];
            let shown = if has_seconds { 3 } else { 2 };
            let at = units.iter().position(|unit| *unit == session.unit).unwrap_or(0) as i64;
            session.unit = units[(at + by).clamp(0, shown - 1) as usize];
        }
        CalendarMove::Time(by) => {
            let held = number.map_or(0, |ms| (ms as i64).rem_euclid(DAY_MS));
            let at = (held / session.unit.ms() % session.unit.count() + by).rem_euclid(session.unit.count());
            if let Some(picker) = state.input_picker.as_mut() {
                picker.date = session;
            }
            return set_time(world, state, input, kind, number, session.unit, at);
        }
    }
    if kind == DateKind::Month {
        session.shown_month = session.active - session.active.rem_euclid(12);
    } else if !matches!(by, CalendarMove::Pages(_)) {
        session.shown_month = month_of(session.active);
    }
    if let Some(picker) = state.input_picker.as_mut() {
        picker.date = session;
    }
    sync(world, state, input);
    false
}

/// Pick the day, week or month the keyboard is on, when the input allows
/// it. Answers whether the value changed and whether anything was picked.
pub fn choose_active(world: &mut World, state: &mut MountedUIInstance) -> Option<bool> {
    let input = picker::open_owner(state)?;
    let active = state.input_picker.as_ref()?.date.active;
    let value = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let kind = DateKind::of(view, input)?;
        if kind == DateKind::Time {
            return Some(false);
        }
        let number = kind.parse(date_time::value(view, input));
        let range = DateRange::of(view, input, kind);
        match kind {
            DateKind::Time => unreachable!(),
            DateKind::Month => range
                .allows(active as f64)
                .then(|| DateKind::Month.format(active as f64))
                .flatten()?,
            DateKind::Week => {
                let monday = active - i64::from(date_time::weekday(active));
                range
                    .allows((monday * DAY_MS) as f64)
                    .then(|| day_value(kind, active, number))
                    .flatten()?
            }
            DateKind::Date => range
                .allows((active * DAY_MS) as f64)
                .then(|| day_value(kind, active, number))
                .flatten()?,
            DateKind::DateTimeLocal => day_value(kind, active, number)?,
        }
    };
    Some(pick(world, state, input, &value))
}
