#[macro_export]
macro_rules! find_reflection {
    ($report:expr, $set_name:expr, $defines:expr $(,)?) => {{
        let report = $report;
        let set_name = $set_name;
        let requested_defines: &[&str] = $defines;
        let defines: std::collections::BTreeSet<String> =
            requested_defines.iter().map(|s| s.to_string()).collect();
        report
            .reflections
            .iter()
            .find(|r| r.set_name == set_name && r.defines == defines)
            .unwrap_or_else(|| {
                panic!("no reflection for set '{set_name}' with defines {defines:?}")
            })
    }};
}

#[macro_export]
macro_rules! binding_at {
    ($reflection:expr, $group:expr, $binding:expr $(,)?) => {{
        let reflection = $reflection;
        let group = $group;
        let binding = $binding;
        reflection
            .groups
            .iter()
            .find(|g| g.group == group)
            .unwrap_or_else(|| panic!("{}: no group {group}", reflection.set_name))
            .entries
            .iter()
            .find(|e| e.binding == binding)
            .unwrap_or_else(|| {
                panic!(
                    "{}: no @group({group}) @binding({binding})",
                    reflection.set_name
                )
            })
    }};
}
