//! The latency, jitter and loss a session simulates, and the launch values
//! that set them. Each applies to the messages this process sends and to those
//! it receives, so one simulated side adds twice the latency to a round trip.
//!
//! - `net.sim.latency` is 0 to 10000 milliseconds.
//! - `net.sim.jitter` is 0 to 10000 milliseconds: the most that a message is
//!   faster or slower than the latency. A delay is never below zero.
//! - `net.sim.loss` is a percentage from 0 to below 100. An unreliable message
//!   that is lost never arrives. A reliable one arrives a round trip of
//!   `net.sim.latency` later for each time it is lost, so loss without a
//!   latency does not delay reliable messages at all.
//!
//! What a driver in the background handles between the start and the next
//! `net_drain` or `net_flush` is not simulated, but a reply to
//! `NetEvent::Connected` always is, because `net_drain` hands the conditions to
//! the driver before it publishes that event.

use std::time::Duration;

use acacia_app::LaunchValues;
use acacia_ecs::{Resource, World};

use crate::core::error::{NetError, needs};
use crate::core::net::{NetSession, SessionGeneration, SessionState};

const LATENCY_KEY: &str = "net.sim.latency";
const JITTER_KEY: &str = "net.sim.jitter";
const TIME_FORM: &str = "a whole number of milliseconds from 0 to 10000, such as `100`";
const LOSS_KEY: &str = "net.sim.loss";
const LOSS_FORM: &str = "a percentage from 0 to below 100, such as `2` or `0.5`, because a reliable message never \
                         gets through a link that loses everything";

const MAX_MILLISECONDS: u64 = 10_000;

/// What the driver does to each message it sends and to each it receives. The
/// default leaves them alone.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct LinkConditions {
    /// How long a message is on its way.
    pub(crate) latency: Duration,
    /// The most that a message is faster or slower than `latency`.
    pub(crate) jitter: Duration,
    /// How many of 100 attempts to deliver a message fail: 0 to below 100.
    pub(crate) loss_percent: f32,
}

impl LinkConditions {
    /// The conditions the launch values describe, with one error for each key
    /// whose value does not have the key's form. Such a key counts as not set.
    fn from_launch(values: &LaunchValues) -> (Self, Vec<NetError>) {
        let mut errors = Vec::new();
        let conditions = Self {
            latency: value_or_default(values, LATENCY_KEY, TIME_FORM, milliseconds, &mut errors),
            jitter: value_or_default(values, JITTER_KEY, TIME_FORM, milliseconds, &mut errors),
            loss_percent: value_or_default(values, LOSS_KEY, LOSS_FORM, percentage, &mut errors),
        };
        (conditions, errors)
    }
}

fn value_or_default<T: Default>(
    values: &LaunchValues,
    key: &str,
    form: &str,
    parse: fn(&str) -> Option<T>,
    errors: &mut Vec<NetError>,
) -> T {
    let Some(text) = values.get(key) else {
        return T::default();
    };
    parse(text).unwrap_or_else(|| {
        errors.push(needs(key, form));
        T::default()
    })
}

fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn milliseconds(text: &str) -> Option<Duration> {
    let milliseconds: u64 = is_decimal(text).then(|| text.parse().ok())??;
    (milliseconds <= MAX_MILLISECONDS).then(|| Duration::from_millis(milliseconds))
}

fn percentage(text: &str) -> Option<f32> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let percentage: f32 = (is_decimal(whole) && is_decimal(fraction)).then(|| text.parse().ok())??;
    (percentage < 100.0).then_some(percentage)
}

/// The last session generation that was given its link conditions.
#[derive(Default)]
pub(crate) struct ConditionedGeneration(SessionGeneration);

impl Resource for ConditionedGeneration {}

/// Give a session that started the conditions the launch values describe, once
/// per generation. This runs before the driver is pumped, so the conditions
/// reach the driver before the session hears of a connection.
pub(crate) fn apply_launch_conditions(world: &mut World) {
    let (generation, conditions, errors) = {
        let Some(session) = world.get_resource::<NetSession>() else {
            return;
        };
        let status = session.status();
        if status.generation == world.resource::<ConditionedGeneration>().0
            || matches!(status.state, SessionState::Stopped | SessionState::Stopping)
        {
            return;
        }
        let (conditions, errors) = world
            .get_resource::<LaunchValues>()
            .map(|values| LinkConditions::from_launch(&values))
            .unwrap_or_default();
        if session.set_link_conditions(conditions).is_err() {
            // The command queue is full. The next call finds it drained.
            return;
        }
        (status.generation, conditions, errors)
    };
    world.resource_mut::<ConditionedGeneration>().0 = generation;
    for error in errors {
        tracing::error!(%error, "a launch value for the simulated link conditions is not used");
    }
    if conditions != LinkConditions::default() {
        tracing::info!(
            latency_ms = conditions.latency.as_millis(),
            jitter_ms = conditions.jitter.as_millis(),
            loss_percent = conditions.loss_percent,
            "the network session simulates link conditions"
        );
    }
}

#[cfg(test)]
#[path = "../tests/core/link/mod.rs"]
mod tests;
