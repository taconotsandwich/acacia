use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::engine::{CurveKeySource, sample_keys};
use crate::{Curve, CurveExtrapolation, CurveInterpolation, CurveKey, Ease};

/// What a sample asked its keys for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Asked {
    Ease(usize),
    Value(usize),
    Key(usize),
}

/// Keys that note every read, and whose ease fails for the indices in `unreadable` with
/// that index.
struct Watched {
    keys: Vec<CurveKey<f32>>,
    unreadable: Vec<usize>,
    asked: RefCell<Vec<Asked>>,
}

impl Watched {
    fn new(keys: &[CurveKey<f32>], unreadable: &[usize]) -> Self {
        Self {
            keys: keys.to_vec(),
            unreadable: unreadable.to_vec(),
            asked: RefCell::new(Vec::new()),
        }
    }

    fn read_ease(&self, index: usize) -> Result<Option<Ease>, usize> {
        if self.unreadable.contains(&index) {
            return Err(index);
        }
        Ok(self.keys[index].ease)
    }

    /// The sample at `time` holding the end values, and what it asked for, in order.
    fn sample(&self, interpolation: CurveInterpolation, time: f32) -> (Result<f32, usize>, Vec<Asked>) {
        self.asked.borrow_mut().clear();
        let clamp = CurveExtrapolation::Clamp;
        let value = sample_keys(self, interpolation, clamp, clamp, time);
        (value, self.asked.borrow().clone())
    }
}

impl CurveKeySource<f32> for Watched {
    type Error = usize;

    fn len(&self) -> usize {
        self.keys.len()
    }

    fn time(&self, index: usize) -> f32 {
        self.keys[index].time
    }

    fn value(&self, index: usize) -> f32 {
        self.asked.borrow_mut().push(Asked::Value(index));
        self.keys[index].value
    }

    fn ease(&self, index: usize) -> Result<Option<Ease>, usize> {
        self.asked.borrow_mut().push(Asked::Ease(index));
        self.read_ease(index)
    }

    fn key(&self, index: usize) -> Result<CurveKey<f32>, usize> {
        self.asked.borrow_mut().push(Asked::Key(index));
        self.read_ease(index)?;
        Ok(self.keys[index])
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        self.keys.binary_search_by(|key| key.time.total_cmp(&time))
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        self.keys.partition_point(|key| key.time.total_cmp(&time).is_le())
    }
}

/// Four keys a second apart; the second and third carry different eases, and every key has
/// tangents.
fn keys() -> Vec<CurveKey<f32>> {
    let key = |time: f32, value: f32, ease: Option<Ease>| CurveKey {
        ease,
        ..CurveKey::hermite(time, value, 0.5, -1.5)
    };
    vec![
        key(0.0, 1.0, None),
        key(1.0, 4.0, Some(Ease::InQuad)),
        key(2.0, -2.0, Some(Ease::OutQuint)),
        key(3.0, 6.0, None),
    ]
}

fn sorted(mut asked: Vec<Asked>) -> Vec<Asked> {
    asked.sort();
    asked
}

const BLENDED: [CurveInterpolation; 3] = [
    CurveInterpolation::Linear,
    CurveInterpolation::CubicSpline,
    CurveInterpolation::CubicHermite,
];

#[test]
fn a_step_read_asks_for_the_held_value_alone() {
    let watched = Watched::new(&keys(), &[]);
    let (value, asked) = watched.sample(CurveInterpolation::Step, 1.5);
    assert_eq!(value, Ok(4.0));
    assert_eq!(asked, [Asked::Value(1)]);
}

#[test]
fn a_linear_read_asks_for_two_values_and_both_eases() {
    let watched = Watched::new(&keys(), &[]);
    let (value, asked) = watched.sample(CurveInterpolation::Linear, 1.5);
    assert_eq!(
        value,
        Ok(Curve::new(keys(), CurveInterpolation::Linear).unwrap().sample(1.5))
    );
    assert_eq!(
        sorted(asked),
        [Asked::Ease(1), Asked::Ease(2), Asked::Value(1), Asked::Value(2)]
    );
}

#[test]
fn a_spline_read_asks_for_its_four_values_and_the_eases_of_its_segment() {
    let watched = Watched::new(&keys(), &[]);
    let (_, asked) = watched.sample(CurveInterpolation::CubicSpline, 1.5);
    assert_eq!(
        sorted(asked),
        [
            Asked::Ease(1),
            Asked::Ease(2),
            Asked::Value(0),
            Asked::Value(1),
            Asked::Value(2),
            Asked::Value(3)
        ]
    );

    let (_, asked) = watched.sample(CurveInterpolation::CubicSpline, 0.5);
    assert_eq!(
        sorted(asked),
        [
            Asked::Ease(0),
            Asked::Ease(1),
            Asked::Value(0),
            Asked::Value(1),
            Asked::Value(2)
        ]
    );

    let (_, asked) = watched.sample(CurveInterpolation::CubicSpline, 2.5);
    assert_eq!(
        sorted(asked),
        [
            Asked::Ease(2),
            Asked::Ease(3),
            Asked::Value(1),
            Asked::Value(2),
            Asked::Value(3)
        ]
    );
}

#[test]
fn a_hermite_read_asks_for_the_two_whole_keys() {
    let watched = Watched::new(&keys(), &[]);
    let (_, asked) = watched.sample(CurveInterpolation::CubicHermite, 1.5);
    assert_eq!(sorted(asked), [Asked::Key(1), Asked::Key(2)]);
}

#[test]
fn watched_keys_sample_as_a_curve_of_the_same_keys_does() {
    let watched = Watched::new(&keys(), &[]);
    for interpolation in [CurveInterpolation::Step, CurveInterpolation::Linear]
        .into_iter()
        .chain(BLENDED)
    {
        let curve = Curve::new(keys(), interpolation).unwrap();
        for time in [0.0, 0.25, 1.0, 1.5, 2.0, 2.75, 3.0] {
            let (value, _) = watched.sample(interpolation, time);
            assert_eq!(value, Ok(curve.sample(time)), "{interpolation:?} at {time}");
        }
    }
}

#[test]
fn only_the_ease_of_the_key_that_starts_a_segment_shapes_it() {
    let mut plain_end = keys();
    plain_end[2].ease = None;
    for interpolation in BLENDED {
        let eased = Curve::new(keys(), interpolation).unwrap().sample(1.5);
        assert_eq!(eased, Curve::new(plain_end.clone(), interpolation).unwrap().sample(1.5));

        let mut plain_start = keys();
        plain_start[1].ease = None;
        assert_ne!(eased, Curve::new(plain_start, interpolation).unwrap().sample(1.5));
    }
}

#[test]
fn an_ease_that_cannot_be_read_fails_a_blended_read_of_its_segment() {
    for interpolation in BLENDED {
        let ending = Watched::new(&keys(), &[2]);
        assert_eq!(ending.sample(interpolation, 1.5).0, Err(2), "{interpolation:?}");
        assert_eq!(ending.sample(interpolation, 2.5).0, Err(2), "{interpolation:?}");
        assert!(ending.sample(interpolation, 0.5).0.is_ok(), "{interpolation:?}");

        let starting = Watched::new(&keys(), &[1]);
        assert_eq!(starting.sample(interpolation, 1.5).0, Err(1), "{interpolation:?}");

        let both = Watched::new(&keys(), &[1, 2]);
        assert_eq!(both.sample(interpolation, 1.5).0, Err(1), "{interpolation:?}");
    }
}

#[test]
fn a_step_read_never_reads_an_ease() {
    let watched = Watched::new(&keys(), &[0, 1, 2, 3]);
    for (time, held) in [(0.0, 1.0), (1.5, 4.0), (2.0, -2.0), (9.0, 6.0)] {
        assert_eq!(watched.sample(CurveInterpolation::Step, time).0, Ok(held));
    }
}
