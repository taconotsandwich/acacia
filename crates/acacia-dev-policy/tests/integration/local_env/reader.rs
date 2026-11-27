use super::*;

impl Checkout {
    fn data(&self, defaults: &str, secrets: Option<&str>) {
        let root = self.dir.path().join("checkout");
        fs::write(root.join(".env"), defaults).unwrap();
        if let Some(secrets) = secrets {
            fs::write(root.join(".env.secrets"), secrets).unwrap();
        }
    }

    fn read(&self, script: &str) -> Command {
        let command = self.command("Linux");
        let args = command
            .get_args()
            .skip(3)
            .map(std::ffi::OsStr::to_os_string)
            .collect::<Vec<_>>();
        let mut reader = super::super::line_endings::bash_command();
        reader.args(["-ec", script, "reader"]).args(args);
        for (key, value) in command.get_envs() {
            if let Some(value) = value {
                reader.env(key, value);
            } else {
                reader.env_remove(key);
            }
        }
        reader.env("ACACIA_CHECK_UNIT", "1").env_remove("ENV_PROBE");
        reader.stdin(Stdio::null());
        reader
    }

    fn value(&self) -> Command {
        self.read(
            r#". "$1"
acacia_local_env "$2"
printf '%s\n' "${ENV_PROBE-unset}"
"#,
        )
    }
}

#[test]
fn shell_secrets_and_defaults_have_each_precedence_pair() {
    for (defaults, secrets, shell, expected) in [
        ("default", Some("secret"), Some("shell"), "shell"),
        ("default", None, Some("shell"), "shell"),
        ("default", Some("secret"), None, "secret"),
        ("default", None, None, "default"),
    ] {
        let checkout = Checkout::new();
        checkout.data(
            &format!("ENV_PROBE={defaults}\n"),
            secrets
                .map(|value| format!("ENV_PROBE={value}\n"))
                .as_deref(),
        );
        let mut command = checkout.value();
        if let Some(value) = shell {
            command.env("ENV_PROBE", value);
        }
        assert_eq!(stdout(command), format!("{expected}\n"));
    }
}

#[test]
fn an_empty_declaration_is_not_exported_and_does_not_mask_a_default() {
    for (defaults, secrets, expected) in [
        ("", None, "unset"),
        ("", Some(""), "unset"),
        ("default", Some(""), "default"),
    ] {
        let checkout = Checkout::new();
        checkout.data(
            &format!("ENV_PROBE={defaults}\n"),
            secrets
                .map(|value| format!("ENV_PROBE={value}\n"))
                .as_deref(),
        );
        assert_eq!(stdout(checkout.value()), format!("{expected}\n"));
    }
    let checkout = Checkout::new();
    checkout.data("ENV_PROBE=default\n", Some("ENV_PROBE=secret\n"));
    let mut command = checkout.value();
    command.env("ENV_PROBE", "");
    assert_eq!(stdout(command), "\n");
}

#[test]
fn values_are_literal_even_with_substitutions_spaces_quotes_and_equals() {
    let checkout = Checkout::new();
    let marker = checkout.dir.path().join("evaluated");
    let value = format!("$(touch {}) 'a b'=$HOME", slashed(&marker));
    checkout.data(&format!("# comment\r\n\r\nENV_PROBE={value}"), None);
    assert_eq!(stdout(checkout.value()), format!("{value}\n"));
    assert!(!marker.exists());
}

#[test]
fn reader_errors_name_only_the_file_and_line_never_a_secret() {
    for invalid in [
        "bad key=private-value",
        "private-value",
        "1KEY=private-value",
    ] {
        let checkout = Checkout::new();
        checkout.data(
            "ENV_PROBE=default\n",
            Some(&format!("# comment\n{invalid}\n")),
        );
        let output = checkout.value().output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("{}/checkout/.env.secrets:2\n", slashed(checkout.dir.path()))
        );
    }
}

#[cfg(unix)]
#[test]
fn the_reader_also_runs_in_posix_sh() {
    let checkout = Checkout::new();
    checkout.data("ENV_PROBE=literal $(false)\n", None);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/local-env");
    let mut command = Command::new("/bin/sh");
    command
        .args([
            "-ec",
            ". \"$1\"; acacia_read_env \"$2\"; printenv ENV_PROBE",
            "reader",
        ])
        .arg(script)
        .arg(checkout.dir.path().join("checkout"))
        .env_remove("ENV_PROBE");
    assert_eq!(stdout(command), "literal $(false)\n");
}

#[test]
fn defaults_are_tracked_and_secrets_are_ignored_without_reading_them() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for args in [
        ["ls-files", "--error-unmatch", ".env"],
        ["check-ignore", "--no-index", ".env.secrets"],
    ] {
        let output = Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
