use super::*;

#[test]
fn build_profile_options_parse_without_losing_paths_or_aot() {
    let cli = Cli::try_parse_from([
        "acacia",
        "build",
        "--profile",
        "release",
        "--output-path",
        "artifacts/player",
        "--startup-node-asset",
        "assets/start.acacia",
        "--aot",
        "true",
    ])
    .unwrap();
    assert!(matches!(cli.command, Commands::Build {
        output_path: Some(output), startup_node_asset: Some(startup), aot: Some(true), ..
    } if output == std::path::Path::new("artifacts/player") && startup == "assets/start.acacia"));
    assert!(
        Cli::try_parse_from([
            "acacia",
            "build",
            "--aot",
            "true",
            "--managed-mode",
            "coreclr",
        ])
        .is_err()
    );
}
