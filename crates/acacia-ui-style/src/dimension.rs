//! The dimensions an authored value carries besides length: angles and times.
//!
//! `deg`, `rad` and `turn` say one rotation in three ways, and `s` and `ms`
//! say one duration in two. Each is read here into the single unit the engine
//! keeps it in, degrees for an angle and seconds for a time, so every consumer
//! works from the same number and no grammar re-decides what a `turn` was
//! worth.
//!
//! A reading that is not a finite number is no value at all: an angle or a
//! duration that overflowed is refused where it is written, rather than stored
//! as an infinity for something downstream to divide by.

use cssparser::{Parser, Token};
use serde::{Deserialize, Serialize};

use crate::calc;

/// Degrees in one full turn.
const DEGREES_PER_TURN: f32 = 360.0;

/// Milliseconds in one second.
const MILLISECONDS_PER_SECOND: f32 = 1000.0;

/// An angle, kept in degrees whichever unit it was written in.
///
/// Every angle is a finite number of degrees: there is no way to build one
/// that is not, so a consumer that rotates by it can do so without asking.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Angle {
    degrees: f32,
}

impl Angle {
    /// No rotation.
    pub const ZERO: Self = Self { degrees: 0.0 };

    /// `degrees` as an angle, unless that is not a finite number.
    pub fn from_degrees(degrees: f32) -> Option<Self> {
        degrees.is_finite().then_some(Self { degrees })
    }

    /// `radians` as an angle, unless the degrees it works out to are not a
    /// finite number.
    pub fn from_radians(radians: f32) -> Option<Self> {
        Self::from_degrees(radians.to_degrees())
    }

    /// `turns` of a full rotation as an angle, unless the degrees it works out
    /// to are not a finite number.
    pub fn from_turns(turns: f32) -> Option<Self> {
        Self::from_degrees(turns * DEGREES_PER_TURN)
    }

    /// `gradians` of a circle (400 per full turn) as an angle, unless the
    /// degrees it works out to are not a finite number.
    pub fn from_gradians(gradians: f32) -> Option<Self> {
        Self::from_degrees(gradians * 0.9)
    }

    /// The angle in degrees, which is how it is kept.
    pub fn degrees(self) -> f32 {
        self.degrees
    }

    /// The same angle in radians.
    pub fn radians(self) -> f32 {
        self.degrees.to_radians()
    }

    /// The same angle in full turns.
    pub fn turns(self) -> f32 {
        self.degrees / DEGREES_PER_TURN
    }
}

/// The one angle `css` writes, when the whole of it writes exactly one.
pub fn parse_angle(css: &str) -> Option<Angle> {
    whole(css, angle)
}

/// The one duration `css` writes, in seconds, when the whole of it writes
/// exactly one.
///
/// A negative time is a reading like any other here. A delay may be negative,
/// which starts an animation part-way through, while a duration may not; which
/// of those a property is, is that property's own answer.
pub fn parse_time(css: &str) -> Option<f32> {
    whole(css, time)
}

/// What `read` makes of the whole of `css`, when nothing is left over.
fn whole<T>(css: &str, read: fn(&mut Parser<'_>) -> Result<T, ()>) -> Option<T> {
    let mut parser = Parser::new(css);
    let value = read(&mut parser).ok()?;
    parser.is_exhausted().then_some(value)
}

/// `<angle>`: a number written with `deg`, `rad` or `turn`, or a math function
/// that works out to one.
///
/// Unlike a length, an angle has no unitless form: `0` is a number, and a
/// property that wants a rotation of nothing takes `0deg`.
pub(crate) fn angle<'i>(input: &mut Parser<'i>) -> Result<Angle, ()> {
    let math = input.try_parse(|input| match calc::parse(input)? {
        calc::Value::Deg(degrees) => Angle::from_degrees(degrees).ok_or(()),
        _ => Err(()),
    });
    if let Ok(angle) = math {
        return Ok(angle);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => in_angle_unit(value, unit).ok_or(()),
        _ => Err(()),
    }
}

/// `<time>`: a number written with `s` or `ms`, or a math function that works
/// out to one. The reading is in seconds.
pub(crate) fn time<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let math = input.try_parse(|input| match calc::parse(input)? {
        calc::Value::Seconds(seconds) => Ok(seconds),
        _ => Err(()),
    });
    if let Ok(seconds) = math {
        return Ok(seconds);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => in_time_unit(value, unit).ok_or(()),
        _ => Err(()),
    }
}

/// The angle `value` written in `unit` stands for, when `unit` names an angle
/// unit. Unit identifiers are ASCII case-insensitive.
pub(crate) fn in_angle_unit(value: f32, unit: &str) -> Option<Angle> {
    if unit.eq_ignore_ascii_case("deg") {
        Angle::from_degrees(value)
    } else if unit.eq_ignore_ascii_case("rad") {
        Angle::from_radians(value)
    } else if unit.eq_ignore_ascii_case("grad") {
        Angle::from_gradians(value)
    } else if unit.eq_ignore_ascii_case("turn") {
        Angle::from_turns(value)
    } else {
        None
    }
}

/// Convert an authored absolute CSS length (`px`, `pt`, `pc`, `in`, `cm`, `mm`,
/// `q`) into CSS logical pixels at 96 DPI.
pub(crate) fn in_absolute_length_unit(value: f32, unit: &str) -> Option<f32> {
    let px = if unit.eq_ignore_ascii_case("px") {
        value
    } else if unit.eq_ignore_ascii_case("in") {
        value * 96.0
    } else if unit.eq_ignore_ascii_case("cm") {
        value * (96.0 / 2.54)
    } else if unit.eq_ignore_ascii_case("mm") {
        value * (96.0 / 25.4)
    } else if unit.eq_ignore_ascii_case("q") {
        value * (96.0 / 101.6)
    } else if unit.eq_ignore_ascii_case("pt") {
        value * (96.0 / 72.0)
    } else if unit.eq_ignore_ascii_case("pc") {
        value * 16.0
    } else {
        return None;
    };
    px.is_finite().then_some(px)
}

/// The duration in seconds that `value` written in `unit` stands for, when
/// `unit` names a time unit.
pub(crate) fn in_time_unit(value: f32, unit: &str) -> Option<f32> {
    let seconds = if unit.eq_ignore_ascii_case("s") {
        value
    } else if unit.eq_ignore_ascii_case("ms") {
        value / MILLISECONDS_PER_SECOND
    } else {
        return None;
    };
    seconds.is_finite().then_some(seconds)
}

#[cfg(test)]
#[path = "tests/dimension/mod.rs"]
mod tests;
