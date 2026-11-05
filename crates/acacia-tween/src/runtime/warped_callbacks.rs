use super::{
    callbacks::CallbackSink,
    playback::{NodeContent, Playback, child_nodes},
    warp::TimeWarp,
};
use crate::{TweenCycleMode, TweenError};

#[derive(Clone, Copy, Default)]
struct FrameMap {
    node: usize,
    leg: u64,
    reverse: bool,
    mirror: bool,
    low: f64,
    high: f64,
    forward: bool,
}

struct Traversal<'a, 'b> {
    playback: &'a Playback,
    frame_from: f64,
    frame_span: f64,
    path: [FrameMap; 65],
    output: &'a mut CallbackSink<'b>,
}

impl Playback {
    pub(super) fn collect_warped_callbacks(
        &self,
        from: f64,
        to: f64,
        include: bool,
        frame_from: f64,
        output: &mut CallbackSink<'_>,
    ) -> Result<(), TweenError> {
        Traversal {
            playback: self,
            frame_from,
            frame_span: to - frame_from,
            path: [FrameMap::default(); 65],
            output,
        }
        .node(0, from, to, include, false, 0)
    }
}

impl Traversal<'_, '_> {
    fn node(
        &mut self,
        index: usize,
        from: f64,
        to: f64,
        include_from: bool,
        inherited_mirror: bool,
        depth: usize,
    ) -> Result<(), TweenError> {
        let node = &self.playback.nodes[index];
        if !node.has_callbacks {
            return Ok(());
        }
        let scale = if node.parent.is_none() {
            1.
        } else {
            node.settings.time_scale
        };
        if scale == 0. {
            return Ok(());
        }
        let from = from * scale - node.settings.delay;
        let to = to * scale - node.settings.delay;
        if from.max(to) < 0. {
            return Ok(());
        }
        let forward = to >= from;
        if node.duration == 0. {
            let crossed = if forward {
                (from < 0. || include_from && from == 0.) && to >= 0.
            } else {
                (from > 0. || include_from && from == 0.) && to <= 0.
            };
            if !crossed {
                return Ok(());
            }
            self.path[depth] = FrameMap {
                node: index,
                ..Default::default()
            };
            for _ in 0..node.settings.repeat.legs {
                if let NodeContent::Callback(callback) = &node.content {
                    let mut at = node.at + node.settings.delay / scale;
                    for map in self.path[..depth].iter().rev() {
                        at = self.parent_time(*map, at);
                    }
                    self.output.emit(
                        if self.frame_span > 0. {
                            ((at - self.frame_from) / self.frame_span).clamp(0., 1.)
                        } else {
                            0.
                        },
                        self.playback.sequence,
                        self.playback.id,
                        callback,
                    )?;
                }
                for child in child_nodes(&self.playback.nodes, index) {
                    self.node(child, 0., 0., true, inherited_mirror, depth + 1)?;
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
        let first = ((from.max(0.) / node.duration).floor() as u64).min(max_leg);
        let last = ((to.max(0.) / node.duration).floor() as u64).min(max_leg);
        let mut leg = first;
        loop {
            let start = if leg == 0 {
                0.
            } else {
                node.duration * leg as f64
            };
            let end = start + node.duration;
            let segment_from = from.clamp(start, end);
            let segment_to = to.clamp(start, end);
            let include = if leg == first {
                include_from || segment_from != from
            } else {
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
                let mirror = inherited_mirror
                    ^ (reverse && node.settings.repeat.mode == TweenCycleMode::Yoyo);
                let (local_from, local_to) = if reverse {
                    (end - segment_from, end - segment_to)
                } else {
                    (segment_from - start, segment_to - start)
                };
                self.path[depth] = FrameMap {
                    node: index,
                    leg,
                    reverse,
                    mirror,
                    low: 0.,
                    high: 1.,
                    forward: local_to >= local_from,
                };
                if let Some(warp) = &node.warp {
                    let from = local_from / node.duration;
                    let to = local_to / node.duration;
                    let mut include = include;
                    for ordinal in 0..warp.spans() {
                        let span = if to >= from {
                            ordinal
                        } else {
                            warp.spans() - ordinal - 1
                        };
                        let (low, high) = warp.span(span, mirror);
                        if from.max(to) < low || from.min(to) > high {
                            continue;
                        }
                        let a = from.clamp(low, high);
                        let b = to.clamp(low, high);
                        if a == b && !include {
                            continue;
                        }
                        self.path[depth].low = a.min(b);
                        self.path[depth].high = a.max(b);
                        let a = TimeWarp::sample(&node.settings.ease, a, mirror) * node.duration;
                        let b = TimeWarp::sample(&node.settings.ease, b, mirror) * node.duration;
                        self.children(index, a, b, include, mirror, depth)?;
                        include = false;
                    }
                } else {
                    self.children(index, local_from, local_to, include, mirror, depth)?;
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

    fn children(
        &mut self,
        index: usize,
        from: f64,
        to: f64,
        include: bool,
        mirror: bool,
        depth: usize,
    ) -> Result<(), TweenError> {
        let playback = self.playback;
        for child in child_nodes(&playback.nodes, index) {
            let at = playback.nodes[child].at;
            self.node(child, from - at, to - at, include, mirror, depth + 1)?;
        }
        Ok(())
    }

    fn parent_time(&self, map: FrameMap, value: f64) -> f64 {
        let node = &self.playback.nodes[map.node];
        let local = if node.warp.is_some() {
            let low = TimeWarp::sample(&node.settings.ease, map.low, map.mirror);
            let high = TimeWarp::sample(&node.settings.ease, map.high, map.mirror);
            let t = if low == high && !map.forward {
                map.high
            } else {
                TimeWarp::inverse(
                    &node.settings.ease,
                    value / node.duration,
                    map.mirror,
                    map.low,
                    map.high,
                )
            };
            t * node.duration
        } else {
            value
        };
        let local = if map.reverse {
            node.duration - local
        } else {
            local
        };
        let start = if map.leg == 0 {
            0.
        } else {
            map.leg as f64 * node.duration
        };
        let scale = if node.parent.is_none() {
            1.
        } else {
            node.settings.time_scale
        };
        node.at + (node.settings.delay + start + local) / scale
    }
}
