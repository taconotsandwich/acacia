//! Where a playing playlist is in its tree. The storage is reserved when the
//! playlist first ticks, so moving through the tree never allocates.

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_device::event::selection::Random;
use acacia_audio_device::{SelectionMode, event::playlist::PlaylistItem};
use acacia_audio_mixer::clock::ScheduledTime;
use acacia_audio_mixer::event::AudioEventId;

/// A segment started ahead of the boundary it takes over on.
#[derive(Clone)]
pub(in crate::event) struct HeldSegment {
    pub child: AudioEventId,
    pub at: ScheduledTime,
    /// The playing segment's voices have their stop at `at`, and the renderer
    /// has no way to take that back.
    pub stop_sent: bool,
}

/// What a playlist keeps while it plays.
pub(in crate::event) struct PlaylistRun {
    pub cursor: PlaylistCursor,
    /// The cursor points at a segment that has not started.
    pub planned: bool,
    /// A segment has started, so the event's own start time is used up.
    pub started: bool,
    pub held: Option<HeldSegment>,
}

impl PlaylistRun {
    pub fn new(root: &PlaylistItem, memory: &AudioMemory) -> Result<Self, AudioError> {
        Ok(Self {
            cursor: PlaylistCursor::new(root, memory)?,
            planned: false,
            started: false,
            held: None,
        })
    }

    /// Nothing is left to start.
    pub fn exhausted(&self) -> bool {
        !self.planned && self.held.is_none() && self.cursor.done
    }
}

/// One node on the path from the root to the current segment.
struct Frame {
    /// The child being played, for a group.
    child: u32,
    /// Children finished in this pass of the group.
    played: u32,
    /// Passes finished.
    pass: u32,
    /// `child` holds a pick from this entry of the group, for a no-repeat pick
    /// to avoid.
    picked: bool,
    /// The order of this pass of a shuffled group, at the group's depth.
    order: DspBuffer<u32>,
}

pub(in crate::event) struct PlaylistCursor {
    frames: DspBuffer<Frame>,
    depth: usize,
    done: bool,
}

impl PlaylistCursor {
    fn new(root: &PlaylistItem, memory: &AudioMemory) -> Result<Self, AudioError> {
        let frames = DspBuffer::try_from_fn(height(root), memory, |depth| {
            Ok(Frame {
                child: 0,
                played: 0,
                pass: 0,
                picked: false,
                order: DspBuffer::filled(widest_shuffle(root, depth), 0, memory)?,
            })
        })?;
        Ok(Self {
            frames,
            depth: 0,
            done: false,
        })
    }

    /// Move to the next segment. False once the tree has played out.
    pub fn advance(&mut self, root: &PlaylistItem, random: &mut Random) -> bool {
        if self.done {
            return false;
        }
        if self.depth == 0 {
            self.enter(root, random);
            return true;
        }
        while self.depth > 0 {
            let level = self.depth - 1;
            let item = self.item_at(root, level);
            let frame = &mut self.frames[level];
            match item {
                PlaylistItem::Segment { loop_count, .. } => {
                    frame.pass = frame.pass.saturating_add(1);
                    if repeats(*loop_count, frame.pass) {
                        return true;
                    }
                }
                PlaylistItem::Group {
                    selection,
                    children,
                    loop_count,
                    ..
                } => {
                    frame.played += 1;
                    let pass_over = frame.played as usize >= per_pass(*selection, children.len());
                    if pass_over {
                        frame.played = 0;
                        frame.pass = frame.pass.saturating_add(1);
                    }
                    if !pass_over || repeats(*loop_count, frame.pass) {
                        let index = pick(frame, *selection, children, random);
                        self.enter(&children[index], random);
                        return true;
                    }
                }
            }
            self.depth = level;
        }
        self.done = true;
        false
    }

    /// The segment the cursor points at.
    pub fn segment<'a>(&self, root: &'a PlaylistItem) -> Option<&'a str> {
        match self.item_at(root, self.depth.checked_sub(1)?) {
            PlaylistItem::Segment { event, .. } => Some(event),
            PlaylistItem::Group { .. } => None,
        }
    }

    /// Start nothing further, wherever the cursor is.
    pub fn finish(&mut self) {
        self.done = true;
    }

    /// Go down from `item` to the first segment it plays.
    fn enter(&mut self, mut item: &PlaylistItem, random: &mut Random) {
        loop {
            let frame = &mut self.frames[self.depth];
            frame.child = 0;
            frame.played = 0;
            frame.pass = 0;
            frame.picked = false;
            self.depth += 1;
            let PlaylistItem::Group {
                selection,
                children,
                ..
            } = item
            else {
                return;
            };
            item = &children[pick(frame, *selection, children, random)];
        }
    }

    fn item_at<'a>(&self, root: &'a PlaylistItem, level: usize) -> &'a PlaylistItem {
        let mut item = root;
        for frame in &self.frames[..level] {
            let PlaylistItem::Group { children, .. } = item else {
                unreachable!("only a group has a level under it");
            };
            item = &children[frame.child as usize];
        }
        item
    }
}

/// Levels from `item` down to its deepest segment.
fn height(item: &PlaylistItem) -> usize {
    match item {
        PlaylistItem::Segment { .. } => 1,
        PlaylistItem::Group { children, .. } => {
            1 + children.iter().map(height).max().unwrap_or_default()
        }
    }
}

/// The most children a shuffled group holds at `depth` under `item`.
fn widest_shuffle(item: &PlaylistItem, depth: usize) -> usize {
    let PlaylistItem::Group {
        selection,
        children,
        ..
    } = item
    else {
        return 0;
    };
    if depth > 0 {
        return children
            .iter()
            .map(|child| widest_shuffle(child, depth - 1))
            .max()
            .unwrap_or_default();
    }
    if matches!(selection, SelectionMode::Shuffle) {
        children.len()
    } else {
        0
    }
}

/// Whether another pass follows `passes` finished ones. Zero repeats until stopped.
fn repeats(loop_count: u32, passes: u32) -> bool {
    loop_count == 0 || passes < loop_count
}

/// How many children one pass of a group plays.
fn per_pass(selection: SelectionMode, children: usize) -> usize {
    match selection {
        SelectionMode::Sequential | SelectionMode::Shuffle => children,
        SelectionMode::Random | SelectionMode::RandomNoRepeat => 1,
    }
}

fn pick(
    frame: &mut Frame,
    selection: SelectionMode,
    children: &[PlaylistItem],
    random: &mut Random,
) -> usize {
    let played = frame.played as usize;
    let index = match selection {
        SelectionMode::Sequential => played,
        SelectionMode::Shuffle => {
            // One Fisher-Yates step per pick, drawing from what this pass has left.
            let order = &mut frame.order[..children.len()];
            if played == 0 {
                for (index, value) in order.iter_mut().enumerate() {
                    *value = index as u32;
                }
            }
            let left = children.len() - played;
            order.swap(random.index(left), left - 1);
            order[left - 1] as usize
        }
        SelectionMode::Random => weighted(children, None, random),
        SelectionMode::RandomNoRepeat => {
            let last = frame.picked.then_some(frame.child as usize);
            weighted(children, last, random)
        }
    };
    frame.child = index as u32;
    frame.picked = true;
    index
}

/// A weighted pick, leaving out `avoid` when anything else remains.
fn weighted(children: &[PlaylistItem], avoid: Option<usize>, random: &mut Random) -> usize {
    let weight = |index: usize, item: &PlaylistItem| match item {
        _ if Some(index) == avoid && children.len() > 1 => 0.0,
        PlaylistItem::Segment { weight, .. } | PlaylistItem::Group { weight, .. } => {
            f64::from(*weight)
        }
    };
    let total: f64 = children
        .iter()
        .enumerate()
        .map(|(index, item)| weight(index, item))
        .sum();
    let mut left = f64::from(random.unit()) * total;
    let mut last = 0;
    for (index, item) in children.iter().enumerate() {
        let share = weight(index, item);
        if share > 0.0 {
            last = index;
            if left < share {
                return index;
            }
            left -= share;
        }
    }
    last
}
