use acacia_audio::{DspEffectConfig, DspEffectKind};

fn enumeration(source: &str, name: &str) -> Vec<(String, usize)> {
    let declaration = format!("public enum {name}");
    let body = source
        .split_once(&declaration)
        .expect("managed effect enum")
        .1;
    let body = body.split_once('{').unwrap().1.split_once('}').unwrap().0;
    body.lines()
        .filter_map(|line| {
            let line = line.trim().trim_end_matches(',');
            if line.is_empty() {
                return None;
            }
            let (name, value) = line
                .split_once('=')
                .expect("explicit managed parameter index");
            Some((name.trim().to_string(), value.trim().parse().unwrap()))
        })
        .collect()
}

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .unwrap()
                .to_uppercase()
                .chain(chars)
                .collect::<String>()
        })
        .collect()
}

#[test]
fn managed_effect_types_and_parameter_indices_match_the_runtime_tables() {
    let source = include_str!("../../../dotnet/Acacia/Engine/AudioEffectParams.cs");
    let types = enumeration(source, "AudioEffectType");
    let expected: Vec<_> = DspEffectKind::ALL
        .iter()
        .map(|kind| (kind.name().to_string(), *kind as usize))
        .collect();
    assert_eq!(types, expected);
    for kind in DspEffectKind::ALL {
        assert_eq!(DspEffectKind::try_from(kind as u8).unwrap(), kind);
        let name = format!("Audio{}Param", kind.name());
        let expected: Vec<_> = kind
            .params()
            .iter()
            .enumerate()
            .map(|(index, param)| (pascal(param.name), index))
            .collect();
        assert_eq!(enumeration(source, &name), expected, "{name}");
        let config = DspEffectConfig::for_kind(kind).unwrap();
        let effect = config.build(512, 2, 48_000);
        assert_eq!(effect.kind(), kind);
        for (index, param) in kind.params().iter().enumerate() {
            assert_eq!(
                effect.param(index),
                Some(param.default),
                "{} / {}",
                kind.name(),
                param.name
            );
        }
    }
    assert!(DspEffectKind::try_from(255).is_err());
}
