use super::*;
use std::time::Duration;

const CASE: &str = "layout.table.rows-200";

fn counted(content: &str) -> Result<Functions, String> {
    let mut functions = Functions::new();
    add(content, &mut functions)?;
    Ok(functions)
}

fn function(name: &str, cost: u64) -> String {
    format!("fn={name}\n0 {cost}\n")
}

fn file(functions: &[(&str, u64)]) -> String {
    let body: String = functions.iter().map(|(name, cost)| function(name, *cost)).collect();
    format!("events: Ir\n{body}")
}

fn keep(home: &Path, selection: &str, id: &str, target: &str, age: u64) {
    let run = Run {
        id: id.into(),
        artifact: storage::Artifact {
            id: "artifact".into(),
            directory: PathBuf::new(),
            provenance: String::new(),
            fingerprint: BTreeMap::new(),
            programs: Vec::new(),
        },
        samples: Vec::new(),
        reference: None,
        baseline_name: None,
        sample_targets: BTreeMap::from([(CASE.to_owned(), target.to_owned())]),
        absent: BTreeMap::new(),
    };
    let path = home.join("runs").join(format!("{selection}.json"));
    storage::write(&path, &run).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age))
        .unwrap();
}

fn output(home: &Path, id: &str, label: &str, side: &str, name: &str, content: &str) {
    let folder = home
        .join("raw")
        .join(id)
        .join("layout")
        .join(label)
        .join("0")
        .join(side);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), content).unwrap();
}

#[test]
fn a_function_is_charged_its_own_instructions_and_not_its_calls() {
    let functions = counted(
        "# callgrind format\nversion: 1\npositions: line\nevents: Ir\nsummary: 0\n\n\
         ob=(1) /tmp/layout-bench\nfl=(1) ???\nfn=(1) layout\n0 50\n\
         cob=(2) /usr/lib/libc.so.6\ncfi=(2) ???\ncfn=(2) malloc\ncalls=3 0\n0 700\n+2 25\n\
         fn=(2)\n* 300\n\
         ob=(2)\nfn=(3) 0x00000000000ab370\n-1 9\n\
         ob=(1)\nfn=(4) 0x0000000000000040\n7 2\n\
         fn=(1)\n0 5\n\
         fn=(5) layout'2\n0 20\nfn=(6) <Tree<'a>>::walk'x\n0 1\nfn=(7) tail'\n0 1\ntotals: 413\n",
    )
    .unwrap();
    assert_eq!(
        functions,
        Functions::from([
            ("layout".to_owned(), 100),
            ("<Tree<'a>>::walk'x".to_owned(), 1),
            ("tail'".to_owned(), 1),
            ("malloc".to_owned(), 300),
            ("0x00000000000ab370 in libc.so.6".to_owned(), 9),
            ("0x0000000000000040 in layout-bench".to_owned(), 2),
        ])
    );
    assert_eq!(functions.values().sum::<u64>(), 413);
}

#[test]
fn the_instruction_column_follows_the_position_and_event_headers() {
    assert_eq!(
        counted("positions: instr line\nevents: Dr Ir Dw\nfn=plain\n0x10 4 7 11 13\n").unwrap(),
        Functions::from([("plain".to_owned(), 11)])
    );
    assert_eq!(
        counted("events: Ir\nfn=first\n1 2\n\nfn=first\n3 4\n").unwrap(),
        Functions::from([("first".to_owned(), 6)])
    );
}

#[test]
fn a_file_that_cannot_be_read_as_callgrind_output_is_refused() {
    for (content, reason) in [
        ("events: Dr\nfn=a\n0 1\n", "Ir event missing"),
        ("fn=a\n0 1\n", "before the events line"),
        ("events: Ir\n0 1\n", "before a function"),
        ("events: Ir\nfn=(9)\n0 1\n", "name id (9) is used before it is defined"),
        ("events: Ir\nfn=(9 a\n0 1\n", "unclosed name id"),
        ("events: Ir\nob=(3)\n", "name id (3) is used before it is defined"),
        (
            "events: Ir\nfn=a\ncfn=(4)\n",
            "name id (4) is used before it is defined",
        ),
        ("events: Ir\nfn=a\n0\n", "has no Ir column"),
        ("events: Ir\nfn=a\n0 many\n", "parse Callgrind cost line"),
    ] {
        let error = counted(content).unwrap_err();
        assert!(error.contains(reason), "{content:?}: {error}");
    }
}

#[test]
fn the_functions_of_a_case_come_from_every_callgrind_file_of_its_newest_run() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    let error = lines(home, CASE).unwrap_err();
    assert!(
        error.contains("no run of this worktree measured layout.table.rows-200"),
        "{error}"
    );

    keep(home, "layout", "older", "layout", 60);
    keep(home, "core", "newer", "layout", 0);
    fs::write(home.join("runs/notes.txt"), "not a run").unwrap();
    let other = home.join("runs/other.json");
    keep(home, "other", "newest", "layout", 0);
    let mut unrelated: Run = storage::read(&other).unwrap();
    unrelated.sample_targets = BTreeMap::from([("layout.inline".to_owned(), "layout".to_owned())]);
    storage::write(&other, &unrelated).unwrap();
    let error = lines(home, CASE).unwrap_err();
    assert!(error.contains("kept no raw output"), "{error}");

    output(home, "older", CASE, "candidate", "callgrind.1", &file(&[("stale", 1)]));
    output(
        home,
        "newest",
        CASE,
        "candidate",
        "callgrind.1",
        &file(&[("unrelated", 1)]),
    );
    output(home, "newer", CASE, "candidate", "stdout.txt", "0 9\n");
    let error = lines(home, CASE).unwrap_err();
    assert!(
        error.contains("layout.table.rows-200 has no Callgrind output"),
        "{error}"
    );

    output(
        home,
        "newer",
        CASE,
        "candidate",
        "callgrind.7",
        &file(&[("hash", 600), ("solve", 250)]),
    );
    output(
        home,
        "newer",
        CASE,
        "candidate",
        "callgrind.7.1",
        &file(&[("solve", 50), ("0x40", 100)]),
    );
    assert_eq!(
        lines(home, CASE).unwrap(),
        [
            "FUNCTIONS layout.table.rows-200 instructions=1000",
            "FUNCTION 600 60.00% hash",
            "FUNCTION 300 30.00% solve",
            "FUNCTION 100 10.00% 0x40",
            "UNNAMED 10.00% of the instructions are in functions listed by address: their binary has no symbol names",
        ]
    );
}

#[test]
fn a_run_beside_a_baseline_names_the_functions_that_moved() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    keep(home, "layout", "run", "layout", 0);
    let current = [("hash", 600), ("solve", 300), ("same", 40), ("added", 60)];
    let before = [("hash", 100), ("solve", 320), ("same", 40), ("removed", 60)];
    output(home, "run", "layout", "candidate", "callgrind.1", &file(&current));
    output(home, "run", "layout", "reference", "callgrind.2", &file(&before));
    assert_eq!(
        lines(home, CASE).unwrap(),
        [
            "FUNCTIONS layout.table.rows-200 instructions=1000 baseline=520",
            "MOVED +500 hash baseline=100 current=600",
            "MOVED +60 added baseline=0 current=60",
            "MOVED -60 removed baseline=60 current=0",
            "MOVED -20 solve baseline=320 current=300",
            "FUNCTION 600 60.00% hash",
            "FUNCTION 300 30.00% solve",
            "FUNCTION 60 6.00% added",
            "FUNCTION 40 4.00% same",
        ]
    );
}

#[test]
fn a_list_stops_at_its_most_expensive_functions() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    keep(home, "layout", "run", "layout", 0);
    let names: Vec<String> = (0..SHOWN + 5).map(|index| format!("f{index:02}")).collect();
    let current: Vec<(&str, u64)> = names.iter().map(|name| (name.as_str(), 10)).collect();
    output(home, "run", CASE, "candidate", "callgrind.1", &file(&current));
    output(home, "run", CASE, "reference", "callgrind.1", &file(&[("gone", 1)]));
    let lines = lines(home, CASE).unwrap();
    let count = |prefix: &str| lines.iter().filter(|line| line.starts_with(prefix)).count();
    assert_eq!((count("MOVED "), count("FUNCTION ")), (SHOWN, SHOWN));
    assert_eq!(lines[1], "MOVED +10 f00 baseline=0 current=10");
    assert_eq!(lines[SHOWN + 1], "FUNCTION 10 3.33% f00");
    assert_eq!(lines.last().unwrap(), "FUNCTION 10 3.33% f24");
}
