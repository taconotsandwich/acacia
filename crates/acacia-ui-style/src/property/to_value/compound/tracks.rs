use super::*;
/// A track template as the flat list a message carries.
///
/// The components come first, in authored order, because the reader takes
/// every record nothing points at as a component. The sizes each repetition
/// holds follow, and the two breadths of each `minmax()` come last, so every
/// composite names one contiguous run of records that lies after it.
pub(super) fn flatten(components: &[TrackComponent]) -> Option<Vec<UiTrack>> {
    let mut records = Vec::new();
    let mut ranges = Vec::new();
    for component in components {
        match component {
            TrackComponent::Single(size) => push_size(&mut records, &mut ranges, *size)?,
            TrackComponent::LineNames(_) => {}
            TrackComponent::Repeat { count, .. } => records.push(UiTrack {
                repeat: UiTrackRepeat::new(match *count {
                    TrackRepeat::Count(count) => UiTrackRepeatData::Count(u32::from(count)),
                    TrackRepeat::AutoFill => UiTrackRepeatData::AutoFill,
                    TrackRepeat::AutoFit => UiTrackRepeatData::AutoFit,
                }),
                ..UiTrack::simple(UiTrackKind::Repeat)
            }),
        }
    }
    for (index, component) in components.iter().enumerate() {
        if let TrackComponent::Repeat { tracks, .. } = component {
            records[index].first_child = records.len() as u32;
            records[index].child_count = tracks.len() as u32;
            for size in tracks {
                push_size(&mut records, &mut ranges, *size)?;
            }
        }
    }
    for (index, size) in ranges {
        records[index].first_child = records.len() as u32;
        records[index].child_count = 2;
        records.push(breadth(size.min)?);
        records.push(breadth(size.max)?);
    }
    Some(records)
}

/// One track size: a single breadth where that is all it says, and otherwise
/// a `minmax()` whose breadths are written once every size has its record.
fn push_size(records: &mut Vec<UiTrack>, ranges: &mut Vec<(usize, TrackSize)>, size: TrackSize) -> Option<()> {
    if size == TrackSize::single(size.max) {
        records.push(breadth(size.max)?);
    } else {
        ranges.push((records.len(), size));
        records.push(UiTrack::simple(UiTrackKind::MinMax));
    }
    Some(())
}

fn breadth(value: TrackBreadth) -> Option<UiTrack> {
    Some(match value {
        TrackBreadth::Auto => UiTrack::simple(UiTrackKind::Auto),
        TrackBreadth::MinContent => UiTrack::simple(UiTrackKind::MinContent),
        TrackBreadth::MaxContent => UiTrack::simple(UiTrackKind::MaxContent),
        TrackBreadth::Px(value) => UiTrack::length(UiLengthPercentage::px(value)),
        TrackBreadth::Percent(value) => UiTrack::length(UiLengthPercentage::percent(value)),
        TrackBreadth::Fr(value) => UiTrack::fraction(value),
        TrackBreadth::FitContent(value) => UiTrack {
            value: length(value)?,
            ..UiTrack::simple(UiTrackKind::FitContent)
        },
    })
}
