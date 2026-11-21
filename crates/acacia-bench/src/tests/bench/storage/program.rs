use super::*;
use crate::bench::storage::Program;
use std::ffi::OsStr;

fn roots() -> (PathBuf, PathBuf) {
    #[cfg(windows)]
    {
        (
            PathBuf::from(r"C:\bench\source inputs"),
            PathBuf::from(r"D:\bench\private inputs"),
        )
    }
    #[cfg(not(windows))]
    {
        (
            PathBuf::from("/bench/source inputs"),
            PathBuf::from("/bench/private inputs"),
        )
    }
}

#[test]
fn relocating_a_program_keeps_paths_structural_until_command_configuration() {
    let (source, destination) = roots();
    let sample_key = "sample\\\"quoted";
    let external = source
        .with_file_name("source inputs-neighbor")
        .join("sample");
    let samples = BTreeMap::from([
        (sample_key.into(), source.join("samples/audio project")),
        ("external".into(), external.clone()),
    ]);
    let literal = serde_json::to_string(&source).unwrap();
    let program = Program {
        target: "fixture-workload".into(),
        executable: source.join("program"),
        working_directory: source.clone(),
        arguments: vec![
            Value::path(source.join("fixture")),
            Value::output_template("--cache={output}/cache", &source),
        ],
        environment: BTreeMap::from([
            (
                "ACACIA_BENCH_SAMPLES".into(),
                Value::Paths { paths: samples },
            ),
            (
                "ACACIA_BENCH_FIXTURE".into(),
                Value::path(source.join("fixture")),
            ),
            ("LITERAL".into(), Value::Text(literal.clone())),
        ]),
    };
    let relocated = program.relocate(&source, &destination);
    let mut command = Command::new(&relocated.executable);
    relocated.configure(&mut command).unwrap();
    assert_eq!(relocated.executable, destination.join("program"));
    assert_eq!(command.get_current_dir(), Some(destination.as_path()));
    let arguments: Vec<OsString> = command.get_args().map(OsStr::to_os_string).collect();
    assert_eq!(arguments[0], destination.join("fixture").as_os_str());
    assert_eq!(
        arguments[1],
        OsString::from(format!("--cache={}/cache", destination.display()))
    );
    let environment: BTreeMap<OsString, OsString> = command
        .get_envs()
        .map(|(key, value)| (key.to_os_string(), value.unwrap().to_os_string()))
        .collect();
    let encoded = environment[OsStr::new("ACACIA_BENCH_SAMPLES")]
        .to_str()
        .unwrap();
    let decoded: BTreeMap<String, PathBuf> = serde_json::from_str(encoded).unwrap();
    assert_eq!(
        decoded[sample_key],
        destination.join("samples/audio project")
    );
    assert_eq!(decoded["external"], external);
    assert!(encoded.contains("\\\\"));
    assert!(encoded.contains("\\\""));
    assert_eq!(
        environment[OsStr::new("ACACIA_BENCH_FIXTURE")],
        destination.join("fixture").as_os_str()
    );
    assert_eq!(environment[OsStr::new("LITERAL")], OsStr::new(&literal));
    assert_eq!(program.executable, source.join("program"));
}

#[test]
fn mixed_templates_relocate_only_explicit_path_parts() {
    let (source, destination) = roots();
    let text = format!(
        "literal={} --first={{output}}/one --second={{output}}/two",
        source.display()
    );
    let mut value = Value::output_template(&text, &source);
    value.relocate(&source, &destination);
    assert_eq!(
        value.render().unwrap(),
        OsString::from(format!(
            "literal={} --first={}/one --second={}/two",
            source.display(),
            destination.display(),
            destination.display()
        ))
    );
    let sibling = source
        .with_file_name("source inputs-neighbor")
        .join("untouched");
    let mut path = Value::path(&sibling);
    path.relocate(&source, &destination);
    assert_eq!(path.render().unwrap(), sibling.as_os_str());
}

#[test]
fn serialized_program_values_preserve_path_types_and_literal_text() {
    let (source, destination) = roots();
    let values = vec![
        Value::Text(source.display().to_string()),
        Value::path(source.join("fixture")),
        Value::Paths {
            paths: BTreeMap::from([("sample".into(), source.join("sample"))]),
        },
        Value::output_template("--input={output}/input", &source),
    ];
    let encoded = serde_json::to_vec(&values).unwrap();
    let mut decoded: Vec<Value> = serde_json::from_slice(&encoded).unwrap();
    for value in &mut decoded {
        value.relocate(&source, &destination);
    }
    assert_eq!(decoded[0].render().unwrap(), source.as_os_str());
    assert_eq!(
        decoded[1].render().unwrap(),
        destination.join("fixture").as_os_str()
    );
    let sample_paths: BTreeMap<String, PathBuf> =
        serde_json::from_str(decoded[2].render().unwrap().to_str().unwrap()).unwrap();
    assert_eq!(sample_paths["sample"], destination.join("sample"));
    assert_eq!(
        decoded[3].render().unwrap(),
        OsString::from(format!("--input={}/input", destination.display()))
    );
}

#[cfg(windows)]
#[test]
fn windows_json_paths_move_between_drive_roots_after_decoding() {
    let source = Path::new(r"C:\old worktree\artifacts\input");
    let destination = Path::new(r"D:\isolated run\reference");
    let mut value = Value::Paths {
        paths: BTreeMap::from([("quoted\"key".into(), source.join(r"samples\audio"))]),
    };
    let before = value.render().unwrap();
    assert!(
        before
            .to_str()
            .unwrap()
            .contains(r"C:\\old worktree\\artifacts\\input")
    );
    value.relocate(source, destination);
    let encoded = value.render().unwrap();
    let decoded: BTreeMap<String, PathBuf> =
        serde_json::from_str(encoded.to_str().unwrap()).unwrap();
    assert_eq!(decoded["quoted\"key"], destination.join(r"samples\audio"));
    assert!(!encoded.to_str().unwrap().contains(r"C:\\old worktree"));
}
