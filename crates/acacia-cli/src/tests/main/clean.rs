use super::*;

fn run(args: &[&str]) -> Result<(), CliError> {
    run_cli(Cli::try_parse_from(args).unwrap().command)
}

#[test]
fn clean_selectors_parse() {
    let cli = Cli::try_parse_from([
        "acacia",
        "clean",
        "--role",
        "server",
        "--target",
        "linux",
        "--profile",
        "dev",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        Commands::Clean { role: Some(RuntimeRole::Server), target: Some(target), profile: Some(profile), .. }
            if target == "linux" && profile == "dev"
    ));
    assert!(Cli::try_parse_from(["acacia", "clean", "--role", "editor"]).is_err());
}

#[test]
fn clean_removes_the_selected_product_and_keeps_the_rest() {
    let project = tempfile::TempDir::new().unwrap();
    let client = project.path().join("builds/client/linux/dev");
    let server = project.path().join("builds/server/linux/dev");
    let imports = project.path().join("caches/imports/client");
    for dir in [&client, &server, &imports] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let project_arg = project.path().to_str().unwrap();
    run(&["acacia", "clean", "--project", project_arg, "--role", "server"]).unwrap();
    assert!(client.exists());
    assert!(!server.exists());
    run(&["acacia", "clean", "--project", project_arg]).unwrap();
    assert!(!client.exists());
    assert!(imports.exists());
}

#[test]
fn clean_rejects_an_unknown_target_and_profile() {
    let project = tempfile::TempDir::new().unwrap();
    let project_arg = project.path().to_str().unwrap();
    assert!(run(&["acacia", "clean", "--project", project_arg, "--target", "plan9"]).is_err());
    assert!(run(&["acacia", "clean", "--project", project_arg, "--profile", "fast"]).is_err());
}
