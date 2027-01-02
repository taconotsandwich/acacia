use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use super::*;

fn influence(joint: u16, weight: f32) -> SkinInfluence {
    SkinInfluence::new(joint, weight)
}

fn weights(influences: &[SkinInfluence]) -> Vec<f32> {
    influences.iter().map(|influence| influence.weight).collect()
}

fn joints(influences: &[SkinInfluence]) -> Vec<u16> {
    influences.iter().map(|influence| influence.joint).collect()
}

#[test]
fn new_sorts_each_vertex_strongest_first_and_normalizes_it() {
    let skin = SkinInfluences::new(
        vec![3, 1],
        vec![
            influence(4, 1.0),
            influence(7, 2.0),
            influence(9, 1.0),
            influence(2, 0.5),
        ],
    )
    .expect("valid influences");

    assert_eq!(skin.vertex_count(), 2);
    let first = skin.vertex(0).expect("first vertex");
    assert_eq!(joints(first), [7, 4, 9]);
    assert_eq!(weights(first), [0.5, 0.25, 0.25]);
    let second = skin.vertex(1).expect("second vertex");
    assert_eq!(joints(second), [2]);
    assert_eq!(weights(second), [1.0]);
    assert_eq!(skin.vertex(2), None);
}

#[test]
fn new_keeps_the_order_of_equal_weights() {
    let skin = SkinInfluences::new(vec![3], vec![influence(5, 1.0), influence(1, 1.0), influence(3, 2.0)])
        .expect("valid influences");

    assert_eq!(joints(skin.vertex(0).expect("vertex")), [3, 5, 1]);
}

#[test]
fn new_takes_more_than_four_influences_per_vertex() {
    let list = (0..6_u16).map(|joint| influence(joint, f32::from(joint + 1))).collect();
    let skin = SkinInfluences::new(vec![6], list).expect("valid influences");

    let vertex = skin.vertex(0).expect("vertex");
    assert_eq!(joints(vertex), [5, 4, 3, 2, 1, 0]);
    assert_eq!(
        weights(vertex),
        [6.0, 5.0, 4.0, 3.0, 2.0, 1.0].map(|weight: f32| weight / 21.0)
    );
    assert_eq!(skin.max_per_vertex(), 6);
}

#[test]
fn new_takes_255_influences_on_one_vertex() {
    let list = (0..255_u16).map(|joint| influence(joint, 1.0)).collect();
    let skin = SkinInfluences::new(vec![255, 0], list).expect("valid influences");

    assert_eq!(skin.vertex(0).expect("vertex").len(), 255);
    assert_eq!(skin.vertex(1), Some(&[][..]));
    assert_eq!(skin.max_per_vertex(), 255);
}

#[test]
fn new_keeps_vertices_without_weight_as_they_are() {
    let skin = SkinInfluences::new(
        vec![0, 2, 1],
        vec![influence(3, 0.0), influence(1, 0.0), influence(2, 4.0)],
    )
    .expect("valid influences");

    assert_eq!(skin.vertex(0), Some(&[][..]));
    let zero = skin.vertex(1).expect("zero-weight vertex");
    assert_eq!(joints(zero), [3, 1]);
    assert_eq!(weights(zero), [0.0, 0.0]);
    assert_eq!(weights(skin.vertex(2).expect("weighted vertex")), [1.0]);
}

#[test]
fn max_per_vertex_reads_the_largest_count() {
    let skin = SkinInfluences::new(vec![1, 3, 2], vec![influence(0, 1.0); 6]).expect("valid influences");

    assert_eq!(skin.max_per_vertex(), 3);
    assert_eq!(SkinInfluences::default().max_per_vertex(), 0);
    assert_eq!(SkinInfluences::default().vertex_count(), 0);
    assert_eq!(SkinInfluences::default().vertex(0), None);
}

#[test]
fn new_refuses_counts_that_do_not_sum_to_the_list() {
    assert_eq!(
        SkinInfluences::new(vec![2, 1], vec![influence(0, 1.0); 2]),
        Err(SkinInfluencesError::CountMismatch { counted: 3, listed: 2 })
    );
    assert_eq!(
        SkinInfluences::new(vec![1], vec![influence(0, 1.0); 2]),
        Err(SkinInfluencesError::CountMismatch { counted: 1, listed: 2 })
    );
}

#[test]
fn new_refuses_weights_that_are_not_finite_or_negative() {
    for weight in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            SkinInfluences::new(
                vec![1, 2],
                vec![influence(0, 1.0), influence(1, 1.0), influence(2, weight)]
            ),
            Err(SkinInfluencesError::WeightNotFinite { vertex: 1, slot: 1 })
        );
    }
    assert_eq!(
        SkinInfluences::new(vec![2], vec![influence(0, -0.5), influence(1, 1.0)]),
        Err(SkinInfluencesError::WeightNegative { vertex: 0, slot: 0 })
    );
}

#[test]
fn new_refuses_weights_whose_sum_is_not_finite() {
    assert_eq!(
        SkinInfluences::new(
            vec![1, 2],
            vec![influence(0, 1.0), influence(0, f32::MAX), influence(1, f32::MAX)]
        ),
        Err(SkinInfluencesError::WeightSumNotFinite { vertex: 1 })
    );
}

#[test]
fn stored_influences_read_back_unchanged() {
    let skin = SkinInfluences::new(
        vec![3, 0, 2],
        vec![
            influence(1, 0.7),
            influence(2, 0.2),
            influence(3, 0.1),
            influence(4, 3.0),
            influence(5, 1.0),
        ],
    )
    .expect("valid influences");

    let text = toml::to_string(&skin).expect("encode");
    let decoded: SkinInfluences = toml::from_str(&text).expect("decode");

    assert_eq!(decoded, skin);
    assert_eq!(decoded.vertex(2), skin.vertex(2));
}

fn decode_stored(counts: Vec<u8>, influences: Vec<SkinInfluence>) -> Result<SkinInfluences, toml::de::Error> {
    #[derive(Serialize)]
    struct Stored {
        counts: Vec<u8>,
        influences: Vec<SkinInfluence>,
    }
    let text = toml::to_string(&Stored { counts, influences }).expect("encode");
    toml::from_str(&text)
}

#[test]
fn stored_influences_are_checked_on_the_way_in() {
    assert!(decode_stored(vec![2], vec![influence(0, 1.0)]).is_err());
    assert!(decode_stored(vec![1], vec![influence(0, f32::NAN)]).is_err());
    assert!(decode_stored(vec![1], vec![influence(0, -0.25)]).is_err());
    assert!(decode_stored(vec![1], vec![influence(0, 1.5)]).is_err());
    assert!(decode_stored(vec![2], vec![influence(0, 0.25), influence(1, 0.75)]).is_err());
    assert!(decode_stored(vec![2], vec![influence(0, 0.75), influence(1, 0.25)]).is_ok());
}

#[test]
fn stored_check_names_what_failed() {
    let stored = |counts: Vec<u8>, influences: Vec<SkinInfluence>| {
        SkinInfluences::try_from(StoredSkinInfluences { counts, influences })
    };

    assert_eq!(
        stored(vec![2], vec![influence(0, 1.0)]),
        Err(SkinInfluencesError::CountMismatch { counted: 2, listed: 1 })
    );
    assert_eq!(
        stored(vec![1, 1], vec![influence(0, 1.0), influence(0, f32::INFINITY)]),
        Err(SkinInfluencesError::WeightNotFinite { vertex: 1, slot: 0 })
    );
    assert_eq!(
        stored(vec![2], vec![influence(0, 1.0), influence(1, -1.0)]),
        Err(SkinInfluencesError::WeightNegative { vertex: 0, slot: 1 })
    );
    assert_eq!(
        stored(
            vec![1, 2],
            vec![influence(0, 1.0), influence(0, 1.0), influence(1, 1.0 + f32::EPSILON)]
        ),
        Err(SkinInfluencesError::WeightAboveOne { vertex: 1, slot: 1 })
    );
    assert_eq!(
        stored(vec![3], vec![influence(0, 0.5), influence(1, 0.2), influence(2, 0.3)]),
        Err(SkinInfluencesError::NotStrongestFirst { vertex: 0 })
    );
    let kept = stored(
        vec![2, 1],
        vec![influence(4, 0.5), influence(2, 0.5), influence(9, 1.0)],
    )
    .expect("stored form");
    assert_eq!(joints(kept.vertex(0).expect("vertex")), [4, 2]);
    assert_eq!(kept.vertex(1), Some(&[influence(9, 1.0)][..]));
}

#[test]
fn errors_say_what_failed() {
    assert_eq!(
        SkinInfluencesError::CountMismatch { counted: 3, listed: 2 }.to_string(),
        "the vertex counts sum to 3 influences but the list holds 2"
    );
    assert_eq!(
        SkinInfluencesError::WeightNegative { vertex: 4, slot: 1 }.to_string(),
        "influence 1 of vertex 4 has a negative weight"
    );
}
