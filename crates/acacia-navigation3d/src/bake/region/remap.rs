use super::CompactHeightfield;

pub(super) fn relabel(chf: &mut CompactHeightfield, from: u16, to: u16) {
    for span in &mut chf.spans {
        if span.region_id == from {
            span.region_id = to;
        }
    }
}

pub(super) fn chase_remap(remap: &[u16], mut id: u16) -> u16 {
    while remap[id as usize] != id {
        id = remap[id as usize];
    }
    id
}
