//! The latency, jitter and loss a session simulates, and the launch values
//! that set them. Each applies to the messages this process sends and to those
//! it receives, so one simulated side adds twice the latency to a round trip.
//! An [inspection command](crate::inspection::NetInspectionCommand) can change
//! them while the session runs, within the limits of the launch values. What it
//! set ends with the session: one that starts again reads its launch values.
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

const MAX_MILLISECONDS: u32 = 10_000;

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
            latency: value_or_default(values, LATENCY_KEY, whole_number, time, &mut errors),
            jitter: value_or_default(values, JITTER_KEY, whole_number, time, &mut errors),
            loss_percent: value_or_default(values, LOSS_KEY, decimal_number, loss, &mut errors),
        };
        (conditions, errors)
    }

    /// These conditions with the given ones in place of their own, or the error
    /// of the first that is outside the limits of its launch key.
    pub(crate) fn with(
        mut self,
        latency_ms: Option<u32>,
        jitter_ms: Option<u32>,
        loss_percent: Option<f32>,
    ) -> Result<Self, NetError> {
        if latency_ms.is_some() {
            self.latency = time(LATENCY_KEY, latency_ms)?;
        }
        if jitter_ms.is_some() {
            self.jitter = time(JITTER_KEY, jitter_ms)?;
        }
        if loss_percent.is_some() {
            self.loss_percent = loss(LOSS_KEY, loss_percent)?;
        }
        Ok(self)
    }
}

/// The time `key` stands for, unless there is no number or it is above the
/// limit.
fn time(key: &str, milliseconds: Option<u32>) -> Result<Duration, NetError> {
    milliseconds
        .filter(|milliseconds| *milliseconds <= MAX_MILLISECONDS)
        .map(|milliseconds| Duration::from_millis(milliseconds.into()))
        .ok_or_else(|| needs(key, TIME_FORM))
}

/// The loss `key` stands for, unless there is no number or it is no percentage
/// below 100.
fn loss(key: &str, percentage: Option<f32>) -> Result<f32, NetError> {
    percentage
        .filter(|percentage| (0.0..100.0).contains(percentage))
        .ok_or_else(|| needs(key, LOSS_FORM))
}

/// What the launch value `key` stands for: `parse` reads the number, and `check`
/// holds it to the limits.
fn value_or_default<N, T: Default>(
    values: &LaunchValues,
    key: &str,
    parse: fn(&str) -> Option<N>,
    check: fn(&str, Option<N>) -> Result<T, NetError>,
    errors: &mut Vec<NetError>,
) -> T {
    let Some(text) = values.get(key) else {
        return T::default();
    };
    check(key, parse(text)).unwrap_or_else(|error| {
        errors.push(error);
        T::default()
    })
}

fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn whole_number(text: &str) -> Option<u32> {
    is_decimal(text).then(|| text.parse().ok())?
}

fn decimal_number(text: &str) -> Option<f32> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    (is_decimal(whole) && is_decimal(fraction)).then(|| text.parse().ok())?
}

/// The last session generation that was given link conditions, and the ones it
/// was given last.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ConditionedGeneration {
    generation: SessionGeneration,
    conditions: LinkConditions,
}

impl Resource for ConditionedGeneration {}

impl ConditionedGeneration {
    /// The same generation with [`LinkConditions::with`] of its conditions.
    pub(crate) fn with(
        self,
        latency_ms: Option<u32>,
        jitter_ms: Option<u32>,
        loss_percent: Option<f32>,
    ) -> Result<Self, NetError> {
        let conditions = self.conditions.with(latency_ms, jitter_ms, loss_percent)?;
        Ok(Self { conditions, ..self })
    }

    /// Have the driver simulate these conditions from now on. When it takes no
    /// command, the session keeps the conditions it has.
    pub(crate) fn simulate(self, world: &mut World) -> Result<(), NetError> {
        world.resource::<NetSession>().set_link_conditions(self.conditions)?;
        *world.resource_mut::<ConditionedGeneration>() = self;
        Ok(())
    }
}

impl NetSession {
    /// What the session of `world` simulates: nothing while none runs, and
    /// nothing before it was given the conditions of its launch values.
    pub(crate) fn simulated_conditions(world: &World) -> LinkConditions {
        let given = world.resource::<ConditionedGeneration>();
        if running_generation(world) == Some(given.generation) {
            given.conditions
        } else {
            LinkConditions::default()
        }
    }

    /// The running session of `world` with its conditions, or `None` when none
    /// runs. One that started is given the conditions its launch values
    /// describe first, once per generation.
    pub(crate) fn conditioned(world: &mut World) -> Result<Option<ConditionedGeneration>, NetError> {
        let Some(generation) = running_generation(world) else {
            return Ok(None);
        };
        let given = *world.resource::<ConditionedGeneration>();
        if given.generation == generation {
            return Ok(Some(given));
        }
        let (conditions, errors) = world
            .get_resource::<LaunchValues>()
            .map(|values| LinkConditions::from_launch(&values))
            .unwrap_or_default();
        let given = ConditionedGeneration { generation, conditions };
        given.simulate(world)?;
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
        Ok(Some(given))
    }
}

/// The generation of the session, unless none runs.
fn running_generation(world: &World) -> Option<SessionGeneration> {
    let status = world.get_resource::<NetSession>()?.status();
    (!matches!(status.state, SessionState::Stopped | SessionState::Stopping)).then_some(status.generation)
}

/// Give a session that started its conditions. This runs before the driver is
/// pumped, so they reach the driver before the session hears of a connection.
pub(crate) fn apply_launch_conditions(world: &mut World) {
    // The command queue can be full. The next call finds it drained.
    let _ = NetSession::conditioned(world);
}

#[cfg(test)]
#[path = "../tests/core/link/mod.rs"]
mod tests;
