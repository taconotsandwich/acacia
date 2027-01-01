use alloc::vec::Vec;
use core::cell::Cell;
use core::convert::Infallible;

use proptest::prelude::*;

use crate::curve::sampling::sample_keys_near;
use crate::engine::{CurveKeySource, CurveSegmentHint, curve_sample_near};
use crate::{Curve, CurveExtrapolation, CurveInterpolation, CurveKey, Ease};

const INTERPOLATIONS: [CurveInterpolation; 4] = [
    CurveInterpolation::Step,
    CurveInterpolation::Linear,
    CurveInterpolation::CubicSpline,
    CurveInterpolation::CubicHermite,
];

const EXTRAPOLATIONS: [CurveExtrapolation; 5] = [
    CurveExtrapolation::Clamp,
    CurveExtrapolation::Loop,
    CurveExtrapolation::PingPong,
    CurveExtrapolation::LoopWithOffset,
    CurveExtrapolation::Linear,
];

/// Keys that count the searches a read makes.
struct Searched {
    keys: Vec<CurveKey<f32>>,
    searches: Cell<usize>,
}

impl Searched {
    /// Eleven keys a second apart.
    fn new() -> Self {
        Self {
            keys: (0..11)
                .map(|key| CurveKey::new(key as f32, (key * key) as f32))
                .collect(),
            searches: Cell::new(0),
        }
    }

    /// How many searches reads at `times` make, each starting from the segment of the one
    /// before. Every value is the one a fresh read gives.
    fn searches(&self, interpolation: CurveInterpolation, times: impl IntoIterator<Item = f32>) -> usize {
        let clamp = CurveExtrapolation::Clamp;
        let curve = crate::engine::curve_from_unchecked_keys(self.keys.clone(), interpolation);
        let mut hint = CurveSegmentHint::default();
        self.searches.set(0);
        for time in times {
            let Ok(value) = sample_keys_near(self, interpolation, clamp, clamp, time, &mut hint);
            assert_eq!(
                value.to_bits(),
                curve.sample(time).to_bits(),
                "{interpolation:?} at {time}"
            );
        }
        self.searches.get()
    }
}

impl CurveKeySource<f32> for Searched {
    type Error = Infallible;

    fn len(&self) -> usize {
        self.keys.len()
    }

    fn time(&self, index: usize) -> f32 {
        self.keys[index].time
    }

    fn value(&self, index: usize) -> f32 {
        self.keys[index].value
    }

    fn ease(&self, index: usize) -> Result<Option<Ease>, Infallible> {
        Ok(self.keys[index].ease)
    }

    fn key(&self, index: usize) -> Result<CurveKey<f32>, Infallible> {
        Ok(self.keys[index])
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        self.searches.set(self.searches.get() + 1);
        self.keys.binary_search_by(|key| key.time.total_cmp(&time))
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        self.searches.set(self.searches.get() + 1);
        self.keys.partition_point(|key| key.time.total_cmp(&time).is_le())
    }
}

#[test]
fn reads_that_move_a_segment_at_most_search_once_in_either_direction() {
    let keys = Searched::new();
    for interpolation in INTERPOLATIONS {
        let forward = (0..39).map(|step| 5.1 + step as f32 * 0.125);
        assert_eq!(keys.searches(interpolation, forward), 1, "{interpolation:?}");
        let backward = (0..39).map(|step| 5.1 - step as f32 * 0.125);
        assert_eq!(keys.searches(interpolation, backward), 1, "{interpolation:?}");
        let held = [7.25; 5];
        assert_eq!(keys.searches(interpolation, held), 1, "{interpolation:?}");
    }
}

#[test]
fn reads_on_the_keys_themselves_do_not_search_again() {
    let keys = Searched::new();
    for interpolation in INTERPOLATIONS {
        let forward = (4..10).map(|key| key as f32);
        assert_eq!(keys.searches(interpolation, forward), 1, "{interpolation:?}");
        let backward = [6.5, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0];
        assert_eq!(keys.searches(interpolation, backward), 1, "{interpolation:?}");
    }
}

#[test]
fn a_seek_further_than_the_segment_beside_searches_once() {
    let keys = Searched::new();
    for interpolation in INTERPOLATIONS {
        let times = [5.5, 8.5, 8.75, 2.5, 2.25, 9.5, 0.5, 0.75];
        assert_eq!(keys.searches(interpolation, times), 5, "{interpolation:?}");
    }
}

#[test]
fn a_time_that_keys_share_is_searched_as_a_fresh_read_does() {
    let mut keys = Searched::new();
    keys.keys[6].time = 5.0;
    keys.keys[7].time = 5.0;
    for interpolation in INTERPOLATIONS {
        let searches = keys.searches(interpolation, [4.5, 5.0, 5.0, 4.75, 7.5]);
        assert!(searches >= 3, "{interpolation:?}: {searches}");
    }
}

fn key() -> impl Strategy<Value = CurveKey<f32>> {
    let ease = prop_oneof![Just(None), Just(Some(Ease::InQuad)), Just(Some(Ease::OutBounce))];
    let tangent = || prop::option::of(-4.0_f32..4.0);
    // Quarters, so that keys often share a time and reads often land on one.
    (0..20_i8, -8.0_f32..8.0, tangent(), tangent(), ease).prop_map(|(time, value, arriving, leaving, ease)| CurveKey {
        in_tangent: arriving,
        out_tangent: leaving,
        ease,
        ..CurveKey::new(f32::from(time) * 0.25, value)
    })
}

fn curve() -> impl Strategy<Value = Curve<f32>> {
    (
        prop::collection::vec(key(), 0..9),
        prop::sample::select(&INTERPOLATIONS[..]),
        prop::sample::select(&EXTRAPOLATIONS[..]),
        prop::sample::select(&EXTRAPOLATIONS[..]),
    )
        .prop_map(|(keys, interpolation, pre, post)| {
            crate::engine::curve_from_unchecked_keys(keys, interpolation)
                .with_pre_extrapolation(pre)
                .with_post_extrapolation(post)
        })
}

fn time() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => (-32..72_i8).prop_map(|time| f32::from(time) * 0.125),
        4 => -4.0_f32..9.0,
        1 => prop::sample::select(&[-0.0, f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY][..]),
    ]
}

proptest! {
    /// One hint is read through by two unrelated curves in turn, as a clip swapped or
    /// reloaded under it is.
    #[test]
    fn a_remembered_read_has_the_bits_of_a_fresh_one(
        curves in [curve(), curve()],
        reads in prop::collection::vec((time(), any::<bool>()), 1..40),
    ) {
        let mut hint = CurveSegmentHint::default();
        for (time, second) in reads {
            let curve = &curves[usize::from(second)];
            let near = curve_sample_near(curve, time, &mut hint);
            prop_assert_eq!(near.to_bits(), curve.sample(time).to_bits(), "{:?} at {}", curve, time);
        }
    }
}
