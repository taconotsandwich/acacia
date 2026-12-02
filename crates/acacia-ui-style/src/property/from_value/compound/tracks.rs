use super::*;
pub(super) fn resolve(reference: UiSliceRef<UiTrack>, arena: &[u8]) -> Option<Vec<TrackComponent>> {
    if reference.count() as usize > MAX_GRID_TRACK_NODES {
        return None;
    }
    let values = list(arena, reference)?;
    let mut referenced = vec![false; values.len()];
    let mut edges = 0usize;
    for value in &values {
        if matches!(value.kind, UiTrackKind::MinMax | UiTrackKind::Repeat) {
            let range = children(*value, values.len())?;
            edges = edges.checked_add(range.len())?;
            if edges > MAX_GRID_TRACK_NODES {
                return None;
            }
            referenced[range].fill(true);
        }
    }
    let mut reader = TrackReader {
        values: &values,
        visited: vec![false; values.len()],
        remaining: MAX_GRID_TRACK_NODES,
    };
    let mut tracks = Vec::new();
    for (index, referenced) in referenced.into_iter().enumerate() {
        if !referenced {
            tracks.push(reader.component(index)?);
        }
    }
    if reader.visited.iter().any(|visited| !visited) || !valid_track_template(&tracks) {
        return None;
    }
    Some(tracks)
}

fn children(value: UiTrack, len: usize) -> Option<std::ops::Range<usize>> {
    let start = value.first_child as usize;
    let end = start.checked_add(value.child_count as usize)?;
    (end <= len).then_some(start..end)
}

struct TrackReader<'a> {
    values: &'a [UiTrack],
    visited: Vec<bool>,
    remaining: usize,
}

impl TrackReader<'_> {
    fn read(&mut self, index: usize) -> Option<UiTrack> {
        self.remaining = self.remaining.checked_sub(1)?;
        self.visited[index] = true;
        self.values.get(index).copied()
    }

    fn component(&mut self, index: usize) -> Option<TrackComponent> {
        if self.values.get(index)?.kind != UiTrackKind::Repeat {
            return Some(TrackComponent::Single(self.size(index)?));
        }
        let value = self.read(index)?;
        let count = match value.repeat.data().ok()? {
            UiTrackRepeatData::Count(value) => {
                TrackRepeat::Count(u16::try_from(value).ok().filter(|value| *value > 0)?)
            }
            UiTrackRepeatData::AutoFill => TrackRepeat::AutoFill,
            UiTrackRepeatData::AutoFit => TrackRepeat::AutoFit,
        };
        let tracks = children(value, self.values.len())?
            .map(|index| self.size(index))
            .collect::<Option<_>>()?;
        Some(TrackComponent::Repeat { count, tracks })
    }

    fn size(&mut self, index: usize) -> Option<TrackSize> {
        let value = self.read(index)?;
        match value.kind {
            UiTrackKind::MinMax => {
                let mut range = children(value, self.values.len())?;
                let min = self.breadth(range.next()?)?;
                let max = self.breadth(range.next()?)?;
                TrackSize::minmax(min, max)
            }
            UiTrackKind::FitContent => Some(TrackSize::single(TrackBreadth::FitContent(length(value.value)?))),
            UiTrackKind::Repeat => None,
            _ => Some(TrackSize::single(breadth(value)?)),
        }
    }

    // Grammar limits depth to repeat -> size -> breadth. Composite children
    // cannot recurse here; the visited check also refuses rootless cycles.
    fn breadth(&mut self, index: usize) -> Option<TrackBreadth> {
        breadth(self.read(index)?)
    }
}

fn length(value: UiLengthPercentage) -> Option<LengthPercentage> {
    nonnegative(value.value)?;
    axis(value)
}

fn breadth(value: UiTrack) -> Option<TrackBreadth> {
    Some(match value.kind {
        UiTrackKind::Auto => TrackBreadth::Auto,
        UiTrackKind::MinContent => TrackBreadth::MinContent,
        UiTrackKind::MaxContent => TrackBreadth::MaxContent,
        UiTrackKind::Length => match length(value.value)? {
            LengthPercentage::Px(value) => TrackBreadth::Px(value),
            LengthPercentage::Percent(value) => TrackBreadth::Percent(value),
            LengthPercentage::Calc(_) => return None,
        },
        UiTrackKind::Fraction => TrackBreadth::Fr(nonnegative(value.scalar)?),
        _ => return None,
    })
}
