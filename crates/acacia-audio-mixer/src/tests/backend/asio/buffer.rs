use super::*;

fn refused(sizes: &BufferSizes, size: FrameCount) -> bool {
    sizes
        .choose(BufferSize::Fixed(size), None)
        .is_err_and(|error| error.kind() == ErrorKind::UnsupportedConfig)
}

fn taken(sizes: &BufferSizes, size: FrameCount) -> bool {
    sizes.choose(BufferSize::Fixed(size), None) == Ok(size)
}

#[test]
fn the_default_is_the_preferred_size() {
    let sizes = BufferSizes::from_driver(441, 44_100, 882, 1).unwrap();
    assert_eq!(sizes.choose(BufferSize::Default, None), Ok(882));
    assert_eq!((sizes.min, sizes.max), (441, 44_100));
}

#[test]
fn linear_steps_count_from_the_smallest_size() {
    let sizes = BufferSizes::from_driver(100, 500, 256, 128).unwrap();
    for size in [100, 228, 356, 484, 256] {
        assert!(taken(&sizes, size), "{size}");
    }
    for size in [0, 99, 101, 128, 485, 500, 612] {
        assert!(refused(&sizes, size), "{size}");
    }
}

#[test]
fn doubling_steps_keep_the_smallest_size_as_their_base() {
    let sizes = BufferSizes::from_driver(48, 400, 96, -1).unwrap();
    for size in [48, 96, 192, 384] {
        assert!(taken(&sizes, size), "{size}");
    }
    for size in [0, 24, 64, 144, 400, 768] {
        assert!(refused(&sizes, size), "{size}");
    }
}

#[test]
fn a_driver_without_a_step_takes_any_size_in_its_range() {
    for granularity in [0, -2, i32::MIN] {
        let sizes = BufferSizes::from_driver(64, 1024, 256, granularity).unwrap();
        for size in [64, 65, 1023, 1024] {
            assert!(taken(&sizes, size), "{size}");
        }
        for size in [63, 1025] {
            assert!(refused(&sizes, size), "{size}");
        }
    }
}

#[test]
fn a_running_driver_lends_only_its_own_size() {
    let sizes = BufferSizes::from_driver(64, 1024, 256, 64).unwrap();
    assert_eq!(sizes.choose(BufferSize::Default, Some(512)), Ok(512));
    assert_eq!(sizes.choose(BufferSize::Fixed(512), Some(512)), Ok(512));
    let error = sizes.choose(BufferSize::Fixed(256), Some(512)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UnsupportedConfig);
}

#[test]
fn sizes_out_of_order_are_brought_into_range() {
    let sizes = |min, max, preferred| {
        let sizes = BufferSizes::from_driver(min, max, preferred, 0)?;
        Some((sizes.min, sizes.max, sizes.preferred))
    };
    assert_eq!(sizes(0, 512, 256), Some((1, 512, 256)));
    assert_eq!(sizes(-8, 512, 1024), Some((1, 512, 512)));
    assert_eq!(sizes(1024, 512, 0), Some((512, 512, 512)));
    assert_eq!(sizes(256, 256, 256), Some((256, 256, 256)));
    assert_eq!(sizes(64, 0, 64), None);
    assert_eq!(sizes(64, -1, 64), None);
}
