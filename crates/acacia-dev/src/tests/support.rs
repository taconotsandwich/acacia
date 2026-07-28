fn test_step(name: &'static str, program: &'static str, args: Vec<&'static str>) -> Step {
    Step::command("test.fixture", name, program, args)
}
fn program_exists(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    program_exists_in_path(program, &path)
}

fn missing_programs_in_path<'a>(programs: &'a [&'a str], path: &OsStr) -> Vec<&'a str> {
    programs
        .iter()
        .copied()
        .filter(|program| !program_exists_in_path(program, path))
        .collect()
}

fn program_exists_in_path(program: &str, path: &OsStr) -> bool {
    std::env::split_paths(path).any(|dir| dir.join(program).is_file())
}
