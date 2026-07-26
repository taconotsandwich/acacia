fn test_step(name: &'static str, program: &'static str, args: Vec<&'static str>) -> Step {
    Step::command("test.fixture", name, program, args)
}
