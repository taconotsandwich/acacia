use crate::settings::TweenCycleMode;

use super::playback::{NodeContent, Playback};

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
        if !self.nodes[0].has_callbacks || to < self.callback_position {
            return;
        }
        let cursor = self.callback_position;
        let include_from = include_from && !self.callbacks_started;
        self.skip_callbacks_through(to);
        if self.has_warps {
            self.collect_warped_callbacks(from.max(cursor), to, include_from, from, output);
            return;
        }
        let span = to - from;
        let factor = if span > 0.0 { 1.0 / span } else { 1.0 };
        self.collect_node(
            0,
            from.max(cursor),
            to,
            include_from,
            factor,
            -from * factor,
            output,
        );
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
        output: &mut Vec<ScheduledNotification>,
    ) {
        let node = &self.nodes[index];
        if !node.has_callbacks {
            return;
        }
        let scale = if node.parent.is_none() {
            1.0
        } else {
            node.settings.time_scale
        };
        if scale == 0.0 {
            return;
        }
        let factor = factor / scale;
        let offset = offset + node.settings.delay * factor;
        let from = from * scale - node.settings.delay;
        let to = to * scale - node.settings.delay;
        if from.max(to) < 0.0 {
            return;
        }
        let forward = to >= from;
        if node.duration == 0.0 {
            let crossed = if forward {
                (from < 0.0 || include_from && from == 0.0) && to >= 0.0
            } else {
                (from > 0.0 || include_from && from == 0.0) && to <= 0.0
            };
            if !crossed {
                return;
            }
            for _ in 0..node.settings.repeat.legs {
                if let NodeContent::Callback(callback) = &node.content {
                    output.push(ScheduledNotification {
                        at: offset,
                        root_order: self.sequence,
                        order: output.len(),
                        notification: super::Notification::Marker {
                            playback: self.lease.identity(),
                            callback: callback.clone(),
                            suppressed: false,
                        },
                    });
                }
                for &child in &node.children {
                    self.collect_node(child, 0.0, 0.0, true, factor, offset, output);
                }
            }
            return;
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
            return;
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
                for &child in &node.children {
                    let at = self.nodes[child].at;
                    self.collect_node(
                        child,
                        local_from - at,
                        local_to - at,
                        include,
                        child_factor,
                        child_offset + at * child_factor,
                        output,
                    );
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
    }
}
