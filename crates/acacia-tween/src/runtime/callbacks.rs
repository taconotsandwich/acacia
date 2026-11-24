use crate::{TweenError, settings::TweenCycleMode};

use super::playback::{NodeContent, Playback, child_nodes};

pub(super) struct ScheduledNotification {
    pub at: f64,
    pub root_order: u64,
    pub order: usize,
    pub notification: super::Notification,
}

impl Playback {
    // The notification cursor never moves backward within one playback. Seek
    // samples values silently and skips crossed markers without rearming them.
    pub fn skip_callbacks_through(&mut self, position: f64) {
        self.callback_position = self.callback_position.max(position);
        self.callbacks_started = true;
    }

    pub fn collect_callbacks(
        &mut self,
        from: f64,
        to: f64,
        include_from: bool,
        output: &mut Vec<ScheduledNotification>,
    ) {
        if !self.has_callbacks {
            return;
        }
        let mut sink = CallbackSink {
            output: Some(output),
            remaining: usize::MAX,
            count: 0,
        };
        self.visit_callbacks(from, to, include_from, &mut sink)
            .expect("preflight bounded deliveries");
        if to >= self.callback_position {
            self.skip_callbacks_through(to);
        }
    }

    pub(super) fn count_callbacks(
        &self,
        from: f64,
        to: f64,
        include_from: bool,
        limit: usize,
    ) -> Result<usize, TweenError> {
        let mut sink = CallbackSink {
            output: None,
            remaining: limit,
            count: 0,
        };
        self.visit_callbacks(from, to, include_from, &mut sink)?;
        Ok(sink.count)
    }

    fn visit_callbacks(
        &self,
        from: f64,
        to: f64,
        include_from: bool,
        output: &mut CallbackSink<'_>,
    ) -> Result<(), TweenError> {
        if !self.has_callbacks || to < self.callback_position {
            return Ok(());
        }
        let include_from = include_from && !self.callbacks_started;
        if self.has_warps {
            return self.collect_warped_callbacks(
                from.max(self.callback_position),
                to,
                include_from,
                from,
                output,
            );
        }
        let span = to - from;
        let factor = if span > 0. { 1. / span } else { 1. };
        self.collect_node(
            0,
            from.max(self.callback_position),
            to,
            include_from,
            factor,
            -from * factor,
            output,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_node(
        &self,
        index: usize,
        from: f64,
        to: f64,
        include_from: bool,
        factor: f64,
        offset: f64,
        output: &mut CallbackSink<'_>,
    ) -> Result<(), TweenError> {
        let node = &self.nodes[index];
        if !node.has_callbacks {
            return Ok(());
        }
        let scale = if node.parent.is_none() {
            1.0
        } else {
            node.settings.time_scale
        };
        if scale == 0.0 {
            return Ok(());
        }
        let factor = factor / scale;
        let offset = offset + node.settings.delay * factor;
        let from = from * scale - node.settings.delay;
        let to = to * scale - node.settings.delay;
        if from.max(to) < 0.0 {
            return Ok(());
        }
        let forward = to >= from;
        if node.duration == 0.0 {
            let crossed = if forward {
                (from < 0.0 || include_from && from == 0.0) && to >= 0.0
            } else {
                (from > 0.0 || include_from && from == 0.0) && to <= 0.0
            };
            if !crossed {
                return Ok(());
            }
            for _ in 0..node.settings.repeat.legs {
                if let NodeContent::Callback(callback) = &node.content {
                    output.emit(offset, self.sequence, self.id, callback)?;
                }
                for child in child_nodes(&self.nodes, index) {
                    self.collect_node(child, 0.0, 0.0, true, factor, offset, output)?;
                }
            }
            return Ok(());
        }
        let max_leg = if node.settings.repeat.legs == 0 {
            u64::MAX
        } else {
            node.settings.repeat.legs - 1
        };
        let total = if node.settings.repeat.legs == 0 {
            f64::INFINITY
        } else {
            node.duration * node.settings.repeat.legs as f64
        };
        if from.min(to) > total {
            return Ok(());
        }
        let first = ((from.max(0.0) / node.duration).floor() as u64).min(max_leg);
        let last = ((to.max(0.0) / node.duration).floor() as u64).min(max_leg);
        let mut leg = first;
        loop {
            let start = if leg == 0 {
                0.0
            } else {
                node.duration * leg as f64
            };
            let end = start + node.duration;
            let segment_from = from.clamp(start, end);
            let segment_to = to.clamp(start, end);
            let include = if leg == first {
                include_from || segment_from != from
            } else {
                // A turnaround visits one endpoint once. A restart visits a
                // distinct start point and may deliver its marker immediately.
                matches!(
                    node.settings.repeat.mode,
                    TweenCycleMode::Restart | TweenCycleMode::Incremental
                )
            };
            if segment_from != segment_to || include {
                let reverse = leg % 2 == 1
                    && matches!(
                        node.settings.repeat.mode,
                        TweenCycleMode::Yoyo | TweenCycleMode::Rewind
                    );
                let (local_from, local_to, child_factor, child_offset) = if reverse {
                    (
                        end - segment_from,
                        end - segment_to,
                        -factor,
                        offset + end * factor,
                    )
                } else {
                    (
                        segment_from - start,
                        segment_to - start,
                        factor,
                        offset + start * factor,
                    )
                };
                for child in child_nodes(&self.nodes, index) {
                    let at = self.nodes[child].at;
                    self.collect_node(
                        child,
                        local_from - at,
                        local_to - at,
                        include,
                        child_factor,
                        child_offset + at * child_factor,
                        output,
                    )?;
                }
            }
            if leg == last {
                break;
            }
            if forward {
                leg += 1;
            } else {
                leg -= 1;
            }
        }
        Ok(())
    }
}

pub(super) struct CallbackSink<'a> {
    output: Option<&'a mut Vec<ScheduledNotification>>,
    remaining: usize,
    count: usize,
}

impl CallbackSink<'_> {
    pub(super) fn emit(
        &mut self,
        at: f64,
        root_order: u64,
        playback: crate::TweenId,
        callback: &crate::bindings::ResolvedCallback,
    ) -> Result<(), TweenError> {
        if self.remaining == 0 {
            return Err(TweenError::CapacityExceeded);
        }
        self.remaining -= 1;
        self.count += 1;
        if let Some(output) = &mut self.output {
            output.push(ScheduledNotification {
                at,
                root_order,
                order: output.len(),
                notification: super::Notification::Marker {
                    playback,
                    callback: callback.clone(),
                    suppressed: false,
                },
            });
        }
        Ok(())
    }
}
