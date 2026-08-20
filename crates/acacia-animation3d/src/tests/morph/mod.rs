use super::*;

#[test]
fn test_morph_weights_set_get() {
    let mut mw = MorphWeights::new();
    mw.set_weight("smile", 0.75);
    assert!((mw.get_weight("smile") - 0.75).abs() < 1e-5);
    assert!((mw.get_weight("blink") - 0.0).abs() < 1e-5);

    // Update existing weight.
    mw.set_weight("smile", 0.5);
    assert!((mw.get_weight("smile") - 0.5).abs() < 1e-5);
}

#[test]
fn test_morph_weights_remove_zero() {
    let mut mw = MorphWeights::new();
    mw.set_weight("frown", 1.0);
    assert_eq!(mw.weights.len(), 1);

    mw.set_weight("frown", 0.0);
    assert_eq!(mw.weights.len(), 0);
    assert!((mw.get_weight("frown") - 0.0).abs() < 1e-5);
}
