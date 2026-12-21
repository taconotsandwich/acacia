//! The values of the date-like inputs: `date`, `month`, `week`, `time` and
//! `datetime-local` (HTML §2.3.5, §4.10.5.1.7 to §4.10.5.1.11).
//!
//! Each holds the string HTML calls valid for its type, or the empty string,
//! and reads it as the number its `min`, `max` and `step` are read in:
//! milliseconds since 1970-01-01T00:00Z for a date, the Monday of a week and
//! a local date and time, months since 1970-01 for a month, and milliseconds
//! since midnight for a time. A local date and time is read as if it were
//! UTC, as HTML says. Years run from 1 to 275760, the last year whose dates
//! a number of milliseconds can still say, which is what browsers accept.

use acacia_core::Entity;

use super::{ControlKind, control_kind};
use crate::ecs_dom::UITreeView;

/// The attribute a date-like input holds its value in.
pub const VALUE: &str = "value";
/// The attribute naming the earliest value a date-like input allows.
pub const MIN: &str = "min";
/// The attribute naming the latest value a date-like input allows.
pub const MAX: &str = "max";
/// The attribute naming the granularity of a date-like input's value.
pub const STEP: &str = "step";

/// Milliseconds in a day.
pub const DAY_MS: i64 = 86_400_000;
/// Milliseconds in a week.
const WEEK_MS: f64 = 604_800_000.0;
/// The latest year a date-like value may name.
pub const MAX_YEAR: i64 = 275_760;
/// Julian day number of the Unix epoch (1970-01-01).
const UNIX_EPOCH_JULIAN_DAY: i64 = 2_440_588;

/// Which date-like type an input is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateKind {
    /// `type=date`: a year, a month and a day.
    Date,
    /// `type=month`: a year and a month.
    Month,
    /// `type=week`: an ISO week-numbering year and a week.
    Week,
    /// `type=time`: a time of day.
    Time,
    /// `type=datetime-local`: a date and a time of day, with no time zone.
    DateTimeLocal,
}

impl DateKind {
    /// The kind an input of `input_type` is, matched ASCII case-insensitively.
    pub fn of_type(input_type: &str) -> Option<Self> {
        let is = |name: &str| input_type.eq_ignore_ascii_case(name);
        if is("date") {
            Some(Self::Date)
        } else if is("month") {
            Some(Self::Month)
        } else if is("week") {
            Some(Self::Week)
        } else if is("time") {
            Some(Self::Time)
        } else if is("datetime-local") {
            Some(Self::DateTimeLocal)
        } else {
            None
        }
    }

    /// The kind `input` is, when it is a date-like input.
    pub fn of(view: UITreeView<'_, '_>, input: Entity) -> Option<Self> {
        if control_kind(view, input) != Some(ControlKind::DateTime) {
            return None;
        }
        view.value(input, "type").and_then(Self::of_type)
    }

    /// Whether the kind holds a date.
    pub fn has_date(self) -> bool {
        !matches!(self, Self::Time)
    }

    /// Whether the kind holds a time of day.
    pub fn has_time(self) -> bool {
        matches!(self, Self::Time | Self::DateTimeLocal)
    }

    /// `text` read as a value of this kind, or `None` when it is not a valid
    /// string of the kind (HTML "convert a string to a number").
    pub fn parse(self, text: &str) -> Option<f64> {
        let mut cursor = Cursor::new(text);
        let number = match self {
            Self::Date => (cursor.date()? * DAY_MS) as f64,
            Self::Month => {
                let (year, month) = cursor.year_month()?;
                ((year - 1970) * 12 + i64::from(month) - 1) as f64
            }
            Self::Week => {
                let (year, week) = cursor.year_week()?;
                (week_monday(year, week) * DAY_MS) as f64
            }
            Self::Time => cursor.time()? as f64,
            Self::DateTimeLocal => {
                let days = cursor.date()?;
                if !cursor.byte(b'T') && !cursor.byte(b' ') {
                    return None;
                }
                (days * DAY_MS + cursor.time()?) as f64
            }
        };
        cursor.done().then_some(number)
    }

    /// The valid string of this kind `number` names, or `None` when it names
    /// none (HTML "convert a number to a string"). A time wraps around the
    /// day; every other kind names nothing outside years 1 to 275760.
    pub fn format(self, number: f64) -> Option<String> {
        if !number.is_finite() || number.abs() > 1e17 {
            return None;
        }
        let whole = number.floor() as i64;
        match self {
            Self::Date => {
                let date = date_from_days(whole.div_euclid(DAY_MS))?;
                let year = i64::from(date.year());
                year_in_range(year).then(|| format!("{year:04}-{:02}-{:02}", u8::from(date.month()), date.day()))
            }
            Self::Month => {
                let year = 1970 + whole.div_euclid(12);
                let month = whole.rem_euclid(12) + 1;
                year_in_range(year).then(|| format!("{year:04}-{month:02}"))
            }
            Self::Week => {
                let date = date_from_days(whole.div_euclid(DAY_MS))?;
                let (year, week, _) = date.to_iso_week_date();
                year_in_range(i64::from(year)).then(|| format!("{year:04}-W{week:02}"))
            }
            Self::Time => Some(format_time(whole.rem_euclid(DAY_MS))),
            Self::DateTimeLocal => {
                let date = date_from_days(whole.div_euclid(DAY_MS))?;
                let year = i64::from(date.year());
                let time = format_time(whole.rem_euclid(DAY_MS));
                year_in_range(year).then(|| format!("{year:04}-{:02}-{:02}T{time}", u8::from(date.month()), date.day()))
            }
        }
    }

    /// `text` as an input of this kind holds it (HTML's value sanitization
    /// algorithm): kept when it is a valid string of the kind, the empty
    /// string when it is not, and a local date and time in its normalized
    /// form.
    pub fn sanitize(self, text: &str) -> String {
        match (self, self.parse(text)) {
            (_, None) => String::new(),
            (Self::DateTimeLocal, Some(number)) => self.format(number).unwrap_or_default(),
            (_, Some(_)) => text.to_owned(),
        }
    }

    /// What one unit of `step` is in this kind's numbers (the step scale
    /// factor).
    fn step_scale(self) -> f64 {
        match self {
            Self::Date => DAY_MS as f64,
            Self::Month => 1.0,
            Self::Week => WEEK_MS,
            Self::Time | Self::DateTimeLocal => 1000.0,
        }
    }

    /// The step an input of this kind has when `step` says none.
    fn default_step(self) -> f64 {
        match self {
            Self::Date | Self::Month | Self::Week => 1.0,
            Self::Time | Self::DateTimeLocal => 60.0,
        }
    }

    /// Where steps count from when neither `min` nor the default value says:
    /// a week counts from the Monday 1969-12-29.
    fn default_step_base(self) -> f64 {
        match self {
            Self::Week => -259_200_000.0,
            _ => 0.0,
        }
    }
}

/// What a date-like input allows: its `min` and `max` when they parse, its
/// step in the kind's numbers (`None` for `step="any"`), and the value steps
/// count from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DateRange {
    pub kind: DateKind,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub base: f64,
}

impl DateRange {
    /// What `input`'s attributes allow it, as an input of `kind`. A `step`
    /// that is not a positive number is the kind's default step, and steps
    /// count from `min`, else from the value the input was written with.
    pub fn of(view: UITreeView<'_, '_>, input: Entity, kind: DateKind) -> Self {
        let read = |name: &str| view.value(input, name).and_then(|text| kind.parse(text));
        let step = match view.value(input, STEP).map(str::trim) {
            Some(text) if text.eq_ignore_ascii_case("any") => None,
            text => Some(
                text.and_then(|text| text.parse::<f64>().ok())
                    .filter(|step| step.is_finite() && *step > 0.0)
                    .unwrap_or(kind.default_step())
                    * kind.step_scale(),
            ),
        };
        let min = read(MIN);
        let base = min
            .or_else(|| {
                view.element(input)
                    .and_then(|el| el.authored_attribute(VALUE))
                    .and_then(|text| kind.parse(text))
            })
            .unwrap_or(kind.default_step_base());
        Self {
            kind,
            min,
            max: read(MAX),
            step,
            base,
        }
    }

    /// Whether `number` lies within `min` and `max`. A time whose `max` is
    /// before its `min` has a range that wraps past midnight.
    pub fn contains(&self, number: f64) -> bool {
        match (self.min, self.max) {
            (Some(min), Some(max)) if self.kind == DateKind::Time && max < min => number >= min || number <= max,
            (min, max) => min.is_none_or(|min| number >= min) && max.is_none_or(|max| number <= max),
        }
    }

    /// Whether `number` is a whole number of steps from the step base.
    pub fn on_step(&self, number: f64) -> bool {
        self.step.is_none_or(|step| {
            let steps = (number - self.base) / step;
            (steps - steps.round()).abs() < 1e-9
        })
    }

    /// Whether the input allows `number`: in range and on a step.
    pub fn allows(&self, number: f64) -> bool {
        self.contains(number) && self.on_step(number)
    }

    /// Whether some value from `first` up to but not including `end` is
    /// allowed, testing each step of `granularity` across it.
    pub fn allows_any(&self, first: f64, end: f64, granularity: f64) -> bool {
        let mut at = first;
        while at < end {
            if self.allows(at) {
                return true;
            }
            at += granularity;
        }
        false
    }
}

/// `input`'s value, when it is a date-like input.
pub fn value<'a>(view: UITreeView<'a, '_>, input: Entity) -> &'a str {
    view.value(input, VALUE).unwrap_or_default()
}

/// What a write of `value` to `input`'s `name` stores instead, when `input`
/// is a date-like input being given a value: the value sanitized.
pub(crate) fn sanitize_write(view: UITreeView<'_, '_>, input: Entity, name: &str, value: &str) -> Option<String> {
    if name != VALUE {
        return None;
    }
    DateKind::of(view, input).map(|kind| kind.sanitize(value))
}

fn date_from_days(days: i64) -> Option<time::Date> {
    let julian = i32::try_from(days.checked_add(UNIX_EPOCH_JULIAN_DAY)?).ok()?;
    time::Date::from_julian_day(julian).ok()
}

fn days_from_date(date: time::Date) -> i64 {
    i64::from(date.to_julian_day()) - UNIX_EPOCH_JULIAN_DAY
}

fn time_month(month: u32) -> Option<time::Month> {
    u8::try_from(month)
        .ok()
        .and_then(|month| time::Month::try_from(month).ok())
}

/// The days since 1970-01-01 of `year`-`month`-`day` in the proleptic
/// Gregorian calendar.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = i32::try_from(year).expect("calendar year within i32 range");
    let month = time_month(month).expect("valid calendar month");
    let day = u8::try_from(day).expect("calendar day within u8 range");
    let date = time::Date::from_calendar_date(year, month, day).expect("valid calendar date");
    days_from_date(date)
}

/// The year, month and day `days` after 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let date = date_from_days(days).expect("days within calendar range");
    (
        i64::from(date.year()),
        u32::from(u8::from(date.month())),
        u32::from(date.day()),
    )
}

/// The days in `month` of `year`.
pub fn days_in_month(year: i64, month: u32) -> u32 {
    let year = i32::try_from(year).expect("calendar year within i32 range");
    let month = time_month(month).expect("valid calendar month");
    u32::from(month.length(year))
}

/// The day of the week of the day `days` after 1970-01-01, from Monday as 0
/// to Sunday as 6. That day was a Thursday.
pub fn weekday(days: i64) -> u32 {
    let date = date_from_days(days).expect("days within calendar range");
    u32::from(date.weekday().number_days_from_monday())
}

/// The ISO week-numbering year and week of the day `days` after 1970-01-01:
/// a week belongs to the year its Thursday is in.
pub fn iso_week(days: i64) -> (i64, u32) {
    let date = date_from_days(days).expect("days within calendar range");
    let (year, week, _) = date.to_iso_week_date();
    (i64::from(year), u32::from(week))
}

/// The day, counted from 1970-01-01, of the Monday of `week` in the ISO
/// week-numbering `year`: week 1 is the week holding January 4.
pub fn week_monday(year: i64, week: u32) -> i64 {
    let year = i32::try_from(year).expect("ISO week year within i32 range");
    let week = u8::try_from(week).expect("ISO week within u8 range");
    let date = time::Date::from_iso_week_date(year, week, time::Weekday::Monday).expect("valid ISO week");
    days_from_date(date)
}

/// The weeks in the ISO week-numbering `year`: 53 when it begins on a
/// Thursday, or on a Wednesday in a leap year, and 52 otherwise.
pub fn weeks_in_year(year: i64) -> u32 {
    let year = i32::try_from(year).expect("ISO week year within i32 range");
    u32::from(time::util::weeks_in_year(year))
}

/// The shortest valid time string for `ms` milliseconds after midnight:
/// seconds only when they are not zero, and a fraction with as few digits
/// as it needs (HTML "valid normalized local date and time string").
pub fn format_time(ms: i64) -> String {
    let (hour, minute) = (ms / 3_600_000, ms / 60_000 % 60);
    let (second, fraction) = (ms / 1000 % 60, ms % 1000);
    if second == 0 && fraction == 0 {
        format!("{hour:02}:{minute:02}")
    } else if fraction == 0 {
        format!("{hour:02}:{minute:02}:{second:02}")
    } else {
        let digits = format!("{fraction:03}");
        format!("{hour:02}:{minute:02}:{second:02}.{}", digits.trim_end_matches('0'))
    }
}

fn year_in_range(year: i64) -> bool {
    (1..=MAX_YEAR).contains(&year)
}

/// A reader over the bytes of a date-like string, failing on the first byte
/// that does not fit.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    fn done(&self) -> bool {
        self.at == self.bytes.len()
    }

    /// Step over `expected` when it is next.
    fn byte(&mut self, expected: u8) -> bool {
        let found = self.bytes.get(self.at) == Some(&expected);
        self.at += usize::from(found);
        found
    }

    /// The run of ASCII digits next, with how many there were.
    fn digits(&mut self) -> (i64, usize) {
        let start = self.at;
        let mut number = 0_i64;
        while let Some(digit) = self.bytes.get(self.at).filter(|byte| byte.is_ascii_digit()) {
            number = number.saturating_mul(10).saturating_add(i64::from(digit - b'0'));
            self.at += 1;
        }
        (number, self.at - start)
    }

    /// Exactly `count` digits next, read as a number.
    fn fixed(&mut self, count: usize) -> Option<u32> {
        let (number, read) = self.digits();
        (read == count).then_some(number as u32)
    }

    /// A year: four or more digits, from 1 to the latest year a value may
    /// name.
    fn year(&mut self) -> Option<i64> {
        let (year, read) = self.digits();
        (read >= 4 && year_in_range(year)).then_some(year)
    }

    fn year_month(&mut self) -> Option<(i64, u32)> {
        let year = self.year()?;
        let month = self.byte(b'-').then(|| self.fixed(2))??;
        (1..=12).contains(&month).then_some((year, month))
    }

    /// A valid date string, as the days since 1970-01-01.
    fn date(&mut self) -> Option<i64> {
        let (year, month) = self.year_month()?;
        let day = self.byte(b'-').then(|| self.fixed(2))??;
        let month = time_month(month)?;
        let date = time::Date::from_calendar_date(i32::try_from(year).ok()?, month, u8::try_from(day).ok()?).ok()?;
        Some(days_from_date(date))
    }

    fn year_week(&mut self) -> Option<(i64, u32)> {
        let year = self.year()?;
        if !self.byte(b'-') || !self.byte(b'W') {
            return None;
        }
        let week = self.fixed(2)?;
        (1..=weeks_in_year(year)).contains(&week).then_some((year, week))
    }

    /// A valid time string, as milliseconds after midnight: hours and
    /// minutes, then seconds with up to three digits of fraction.
    fn time(&mut self) -> Option<i64> {
        let hour = self.fixed(2).filter(|hour| *hour < 24)?;
        let minute = self.byte(b':').then(|| self.fixed(2))?.filter(|minute| *minute < 60)?;
        let mut ms = i64::from(hour) * 3_600_000 + i64::from(minute) * 60_000;
        if self.byte(b':') {
            ms += i64::from(self.fixed(2).filter(|second| *second < 60)?) * 1000;
            if self.byte(b'.') {
                let (fraction, read) = self.digits();
                if !(1..=3).contains(&read) {
                    return None;
                }
                ms += fraction * 10_i64.pow(3 - read as u32);
            }
        }
        Some(ms)
    }
}
