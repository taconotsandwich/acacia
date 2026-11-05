use super::playback::{Node, NodeContent, Playback};
use crate::{TweenCycleMode, TweenOutcome, TweenValue};
use acacia_ecs::World;
use smallvec::SmallVec;

pub(super) struct GroupOffset {
    pub group: usize,
    pub from: Option<TweenValue>,
    pub to: Option<TweenValue>,
}

#[derive(Clone, Copy)]
enum CaptureKind {
    Leaf,
    GroupStart,
    GroupEnd,
}

#[derive(Clone, Copy)]
pub(super) struct CaptureEvent {
    pub at: f64,
    node: usize,
    kind: CaptureKind,
    order: usize,
}

pub(super) fn prepare_offsets(nodes: &mut [Node]) {
    for i in 0..nodes.len() {
        if !matches!(nodes[i].content, NodeContent::Leaf { .. }) {
            continue;
        }
        let mut parent = nodes[i].parent;
        while let Some(group) = parent {
            if nodes[group].settings.repeat.mode == TweenCycleMode::Incremental
                || nodes[group].warp.is_some()
            {
                nodes[i].offsets.push(GroupOffset {
                    group,
                    from: None,
                    to: None,
                });
            }
            parent = nodes[group].parent;
        }
    }
}

impl Playback {
    pub(super) fn rebuild_captures(&mut self) {
        self.capture_cursor = 0;
        if let [node] = &mut self.nodes[..] {
            // A lone node is a root, with no parent to convert through and at most
            // one capture to order.
            let at = node.settings.delay + node.at;
            node.first_start = at;
            self.capture_order = if matches!(node.content, NodeContent::Leaf { from: None, .. }) {
                SmallVec::from_buf([CaptureEvent {
                    at,
                    node: 0,
                    kind: CaptureKind::Leaf,
                    order: 0,
                }])
            } else {
                SmallVec::new()
            };
            return;
        }
        self.capture_order.clear();
        for i in 0..self.nodes.len() {
            let at = self.absolute_time(i, 0.);
            self.nodes[i].first_start = at;
            let node = &self.nodes[i];
            if matches!(node.content, NodeContent::Leaf { from: None, .. }) {
                self.capture_order.push(CaptureEvent {
                    at,
                    node: i,
                    kind: CaptureKind::Leaf,
                    order: i * 2,
                });
            }
            if matches!(node.content, NodeContent::Sequence)
                && (node.settings.repeat.mode == TweenCycleMode::Incremental || node.warp.is_some())
            {
                let needs = |end| {
                    self.nodes[i + 1..node.subtree_end].iter().any(|child| {
                        child.offsets.iter().any(|offset| {
                            offset.group == i
                                && if end {
                                    offset.to.is_none()
                                } else {
                                    offset.from.is_none()
                                }
                        })
                    })
                };
                if needs(false) {
                    self.capture_order.push(CaptureEvent {
                        at,
                        node: i,
                        kind: CaptureKind::GroupStart,
                        order: i * 2,
                    });
                }
                if node.settings.repeat.mode == TweenCycleMode::Incremental && needs(true) {
                    self.capture_order.push(CaptureEvent {
                        at: self.absolute_time(i, node.duration),
                        node: i,
                        kind: CaptureKind::GroupEnd,
                        order: node.subtree_end * 2 - 1,
                    });
                }
            }
        }
        self.capture_order.sort_unstable_by(|a, b| {
            a.at.total_cmp(&b.at)
                .then_with(|| a.order.cmp(&b.order))
                .then_with(|| b.node.cmp(&a.node))
        });
    }

    fn absolute_time(&self, index: usize, mut at: f64) -> f64 {
        let mut current = Some(index);
        while let Some(index) = current {
            let node = &self.nodes[index];
            let scale = if node.parent.is_none() {
                1.
            } else {
                node.settings.time_scale
            };
            if scale == 0. {
                return f64::INFINITY;
            }
            at = (node.settings.delay + at) / scale + node.at;
            current = node.parent;
            if let Some(parent) = current {
                let parent = &self.nodes[parent];
                if let Some(warp) = &parent.warp {
                    if parent.duration > 0. {
                        at = warp.first_crossing(&parent.settings.ease, at / parent.duration)
                            * parent.duration;
                    }
                }
            }
        }
        at
    }

    pub(super) fn capture_through(
        &mut self,
        world: &mut World,
        outputs: &mut crate::output::OutputQueue,
        elapsed: f64,
        mut staged_capture: Option<f64>,
    ) -> Result<(), TweenOutcome> {
        while let Some(event) = self.capture_order.get(self.capture_cursor).copied() {
            if !event.at.is_finite() || event.at > elapsed {
                break;
            }
            match event.kind {
                CaptureKind::Leaf => {
                    if staged_capture != Some(event.at) {
                        self.write_at(world, outputs, event.at)?;
                    }
                    if let NodeContent::Leaf { target, from, .. } =
                        &mut self.nodes[event.node].content
                    {
                        *from = Some(target.read(world)?);
                    }
                }
                CaptureKind::GroupStart => {
                    self.write_group_start(world, outputs, event.at, event.node)?;
                    self.capture_group(world, event.node, false)?;
                }
                CaptureKind::GroupEnd => {
                    // Sample the ending first leg exactly, before right-continuous
                    // repetition moves the playhead to the next iteration.
                    self.write_group_endpoint(world, outputs, event.at, event.node)?;
                    self.capture_group(world, event.node, true)?;
                }
            }
            staged_capture = None;
            self.capture_cursor += 1;
        }
        Ok(())
    }

    fn capture_group(
        &mut self,
        world: &World,
        group: usize,
        end: bool,
    ) -> Result<(), TweenOutcome> {
        let limit = self.nodes[group].subtree_end;
        for node in &mut self.nodes[group + 1..limit] {
            let Some(offset) = node.offsets.iter_mut().find(|offset| offset.group == group) else {
                continue;
            };
            let slot = if end {
                &mut offset.to
            } else {
                &mut offset.from
            };
            if slot.is_some() {
                continue;
            }
            if let NodeContent::Leaf { target, .. } = &node.content {
                *slot = Some(target.read(world)?);
            }
        }
        Ok(())
    }
}
