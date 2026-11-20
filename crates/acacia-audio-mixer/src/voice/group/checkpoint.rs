use super::*;

impl GroupStart {
    pub(crate) fn from_checkpoint(
        initial: RecordedGroupGate,
        outcome: RecordedGroupGate,
        frame: u64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let result = Self::replay(outcome, memory)?;
        let invalid = || acacia_audio_core::AudioError::InvalidParameter {
            name: "recorded group checkpoint",
            reason: "initial state and outcome disagree with the capture boundary",
        };
        let initial_frame = match initial {
            RecordedGroupGate::Started {
                render_frame,
                dsp_sample,
            } => {
                if dsp_sample >= REJECTED || outcome != initial {
                    return Err(invalid());
                }
                Some(render_frame)
            }
            RecordedGroupGate::Cancelled { render_frame }
            | RecordedGroupGate::Rejected { render_frame } => render_frame,
            RecordedGroupGate::Waiting => None,
        };
        if initial_frame.is_some_and(|at| at > frame) {
            return Err(invalid());
        }
        let valid = match (initial, outcome) {
            (RecordedGroupGate::Waiting, RecordedGroupGate::Waiting) => true,
            (RecordedGroupGate::Waiting, RecordedGroupGate::Started { render_frame, .. }) => {
                render_frame >= frame
            }
            (
                RecordedGroupGate::Waiting,
                RecordedGroupGate::Cancelled { render_frame }
                | RecordedGroupGate::Rejected { render_frame },
            ) => render_frame.is_none_or(|at| at >= frame),
            (RecordedGroupGate::Started { .. }, _) => outcome == initial,
            (
                RecordedGroupGate::Cancelled {
                    render_frame: before,
                },
                RecordedGroupGate::Cancelled {
                    render_frame: after,
                },
            )
            | (
                RecordedGroupGate::Rejected {
                    render_frame: before,
                },
                RecordedGroupGate::Rejected {
                    render_frame: after,
                },
            ) => before.map_or_else(
                || after.is_none_or(|at| at >= frame),
                |at| after == Some(at),
            ),
            _ => false,
        };
        if !valid {
            return Err(invalid());
        }
        match initial {
            RecordedGroupGate::Waiting => {}
            RecordedGroupGate::Started {
                dsp_sample,
                render_frame,
            } => {
                result.sample.store(dsp_sample, Ordering::Relaxed);
                result.started_frame.store(render_frame, Ordering::Relaxed);
            }
            RecordedGroupGate::Cancelled { render_frame }
            | RecordedGroupGate::Rejected { render_frame } => {
                result.sample.store(
                    if matches!(initial, RecordedGroupGate::Cancelled { .. }) {
                        CANCELLED
                    } else {
                        REJECTED
                    },
                    Ordering::Relaxed,
                );
                result
                    .terminal_frame
                    .store(render_frame.unwrap_or(u64::MAX), Ordering::Relaxed);
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
#[path = "../../tests/voice/group/checkpoint.rs"]
mod tests;
