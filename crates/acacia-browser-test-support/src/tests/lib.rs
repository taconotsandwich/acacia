use super::*;

#[test]
fn every_launch_passes_the_credential_isolation_flags_whole() {
    let config = config(
        Path::new("chrome"),
        Path::new("profile"),
        &Launch::default(),
    );
    let config = format!("{config:?}");
    for flag in CREDENTIAL_ISOLATION_ARGS {
        let arg = format!("Arg {{ key: {:?}, values: [] }}", flag_name(flag));
        assert!(
            config.contains(&arg),
            "{flag} is not passed whole: {config}"
        );
    }
}
