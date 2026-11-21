use super::*;
use acacia_bench::registry::{BenchmarkRegistry, Capability};

fn registry() -> BenchmarkRegistry {
    crate::test_support::registry(
        r#"
schema_version=1
sets=["smoke"]
[[targets]]
id="work"
sets=["smoke"]
runner="command"
source="work.py"
command=["python3","{output}/work.py"]
cases=["work.case"]
metric="count"
"#,
    )
    .unwrap()
}

#[test]
fn unavailable_platforms_skip_all_tools_and_capability_processes() {
    let mut registry = registry();
    registry.capabilities.insert(
        "absent-host".into(),
        Capability {
            platforms: vec!["unsupported-host".into()],
            probe: Some("this-probe-must-never-execute".into()),
            tools: BTreeMap::from([("acacia-no-such-tool".into(), vec!["--version".into()])]),
            ..Default::default()
        },
    );
    registry.targets.get_mut("work").unwrap().capabilities = vec!["absent-host".into()];
    let directory = tempfile::tempdir().unwrap();
    let available = preflight(directory.path(), &registry.select("all").unwrap()).unwrap();
    assert_eq!(available["work"], Some("absent-host".into()));
}

#[test]
fn missing_target_or_capability_tools_make_only_their_targets_unavailable() {
    for capability_tool in [false, true] {
        let mut registry = registry();
        let tools = BTreeMap::from([("acacia-no-such-tool".into(), vec!["--version".into()])]);
        if capability_tool {
            registry.capabilities.insert(
                "tools".into(),
                Capability {
                    tools,
                    ..Default::default()
                },
            );
            registry.targets.get_mut("work").unwrap().capabilities = vec!["tools".into()];
        } else {
            registry.targets.get_mut("work").unwrap().tools = tools;
        }
        let directory = tempfile::tempdir().unwrap();
        let selection = registry.select("all").unwrap();
        let available = preflight(directory.path(), &selection).unwrap();
        assert!(
            available["work"]
                .as_ref()
                .unwrap()
                .contains("acacia-no-such-tool")
        );
        assert!(
            available_selection(&selection, &available)
                .targets
                .is_empty()
        );
    }
}
