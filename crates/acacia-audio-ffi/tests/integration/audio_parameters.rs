use acacia_audio::{AudioMemory, DspEffectConfig, DspEffectKind};
use std::collections::BTreeMap;
use std::process::Command;

fn managed_enumerations() -> BTreeMap<String, BTreeMap<String, usize>> {
    let scratch = tempfile::tempdir().expect("managed enum build directory");
    let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-audio/tests/fixtures/audio-parameters/AudioParameters.csproj");
    let output_dir = scratch.path().join("bin");
    let build = Command::new("dotnet")
        .arg("build")
        .arg(project)
        .args(["--nologo", "--verbosity", "quiet", "--output"])
        .arg(&output_dir)
        .arg(format!(
            "-p:BaseIntermediateOutputPath={}/obj/",
            scratch.path().display()
        ))
        .output()
        .expect("build the compiled managed audio parameter contract with dotnet");
    assert!(
        build.status.success(),
        "managed enum build failed:\n{}\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new("dotnet")
        .arg(output_dir.join("AudioParameters.dll"))
        .output()
        .expect("run the compiled managed enum reflection contract");
    assert!(
        run.status.success(),
        "managed reflection failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    toml::from_str(std::str::from_utf8(&run.stdout).expect("UTF-8 enum data"))
        .expect("compiled enum names and values")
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
    let managed = managed_enumerations();
    let memory = AudioMemory::default();
    // AudioEffectType and one parameter enum per built-in kind; a custom
    // effect reports its own table.
    assert_eq!(managed.len(), DspEffectKind::ALL.len());
    let expected: BTreeMap<_, _> = DspEffectKind::ALL
        .iter()
        .map(|kind| (kind.name().to_string(), *kind as usize))
        .collect();
    assert_eq!(managed["AudioEffectType"], expected);
    for kind in DspEffectKind::ALL {
        assert_eq!(DspEffectKind::try_from(kind as u8).unwrap(), kind);
        if kind == DspEffectKind::Custom {
            assert!(kind.params().is_empty());
            assert!(DspEffectConfig::for_kind(kind).is_err());
            continue;
        }
        let name = format!("Audio{}Param", kind.name());
        let expected: BTreeMap<_, _> = kind
            .params()
            .iter()
            .enumerate()
            .map(|(index, param)| (pascal(&param.name), index))
            .collect();
        assert_eq!(managed[&name], expected, "{name}");
        let config = DspEffectConfig::for_kind(kind).unwrap();
        let effect = config.build(512, 2, 48_000, &memory).unwrap();
        assert_eq!(effect.kind(), kind);
        for (index, param) in kind.params().iter().enumerate() {
            assert_eq!(
                effect.param(index),
                Some(param.default_value()),
                "{} / {}",
                kind.name(),
                param.name
            );
        }
    }
    assert!(DspEffectKind::try_from(255).is_err());
}
