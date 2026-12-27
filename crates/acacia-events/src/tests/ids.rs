use crate::{EventBlock, EventId};

#[test]
fn an_id_splits_into_its_domain_block_and_its_offset_in_the_block() {
    for (id, base, index, offset) in [
        (EventId::APP_QUIT, EventBlock::CORE, 0, 0),
        (EventId::MONITORS_CHANGED, EventBlock::CORE, 0, 6),
        (EventId::UI_KEY, EventBlock::UI, 5, 14),
        (EventId::NET_ERROR, EventBlock::VIDEO_NET, 9, 18),
    ] {
        assert_eq!(EventBlock::base(id), base);
        assert_eq!((EventBlock::index(id), id.block_index()), (index, index));
        assert_eq!((EventBlock::offset(id), id.block_offset()), (offset, offset));
        assert_eq!(EventId::from_raw(base + u16::from(offset)), id);
    }
}
