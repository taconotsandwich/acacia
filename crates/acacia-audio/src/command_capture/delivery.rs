use serde::{Deserialize, Serialize};

use super::super::graph_replay::ReplayContext;
use crate::command::DeliveryCommand;
use crate::{AudioCommand, AudioError};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Recorded {}

pub(super) type Borrowed<'a> = Recorded;

pub(super) fn capture(command: &DeliveryCommand) -> Option<Borrowed<'_>> {
    match *command {}
}

pub(super) fn kind(command: &DeliveryCommand) -> &'static str {
    match *command {}
}

impl Recorded {
    pub(super) fn prepare(
        self,
        _layout: &crate::SpeakerLayout,
        _rate: u32,
        _context: &mut ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        match self {}
    }
}
