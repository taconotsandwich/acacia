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

#[test]
fn test_scripted_morph_weights_keep_an_explicit_zero() {
    let mut scripted = ScriptedMorphWeights::default();
    assert!(scripted.is_empty());

    scripted.set_weight("smile", 0.75);
    assert_eq!(scripted.get_weight("smile"), Some(0.75));
    assert_eq!(scripted.get_weight("blink"), None);

    // Zero is a pose a script can hold, not a withdrawal: it has to keep
    // overriding whatever animation evaluates for that target.
    scripted.set_weight("smile", 0.0);
    assert_eq!(scripted.weights.len(), 1);
    assert_eq!(scripted.get_weight("smile"), Some(0.0));
}

#[test]
fn test_morph_binding_signature_ignores_target_order() {
    let forward = morph_binding_signature(&["vrc.v_aa", "vrc.v_ih"]);
    assert_eq!(forward, 0x477596a439d6e1d2);
    assert_eq!(morph_binding_signature(&["vrc.v_ih", "vrc.v_aa"]), forward);
}

#[test]
fn test_morph_binding_signature_of_no_targets() {
    let names: [&str; 0] = [];
    assert_eq!(morph_binding_signature(&names), 0x1e49bf88cb665824);
}

#[test]
fn test_morph_target_data_signs_its_own_target_names() {
    let data = MorphTargetData {
        vertex_count: 0,
        targets: vec![
            MorphTarget {
                name: "vrc.v_ih".to_string(),
                default_weight: 0.0,
                position_deltas: Vec::new(),
                normal_deltas: Vec::new(),
            },
            MorphTarget {
                name: "vrc.v_aa".to_string(),
                default_weight: 0.0,
                position_deltas: Vec::new(),
                normal_deltas: Vec::new(),
            },
        ],
    };

    assert_eq!(data.binding_signature(), 0x477596a439d6e1d2);
}
