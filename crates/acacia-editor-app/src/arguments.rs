use std::{ffi::OsString, path::PathBuf};

#[derive(Default)]
pub struct EditorArguments {
    pub project: Option<OsString>,
    pub serve: Option<PathBuf>,
}

impl EditorArguments {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut parsed = Self::default();
        let mut args = args.into_iter();
        let mut positional = false;
        while let Some(arg) = args.next() {
            if !positional && arg == "--" {
                positional = true;
                continue;
            }
            if !positional && arg == "--serve" {
                let path = args
                    .next()
                    .filter(|value| !value.is_empty())
                    .ok_or("--serve requires a socket path")?;
                if parsed.serve.replace(path.into()).is_some() {
                    return Err("--serve may only be specified once".into());
                }
                continue;
            }
            if !positional && arg.to_string_lossy().starts_with('-') {
                return Err(format!(
                    "unknown editor argument: {}",
                    arg.to_string_lossy()
                ));
            }
            if parsed.project.replace(arg).is_some() {
                return Err("the editor accepts one project path".into());
            }
        }
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_options_do_not_become_the_project_path() {
        for args in [
            ["--serve", "/tmp/editor.sock", "/projects/game"],
            ["/projects/game", "--serve", "/tmp/editor.sock"],
        ] {
            let parsed = EditorArguments::parse(args.map(OsString::from)).unwrap();
            assert_eq!(parsed.project, Some("/projects/game".into()));
            assert_eq!(parsed.serve, Some("/tmp/editor.sock".into()));
        }
        let parsed = EditorArguments::parse(["--", "-game"].map(OsString::from)).unwrap();
        assert_eq!(parsed.project, Some("-game".into()));
        assert!(EditorArguments::parse(["--serve"].map(OsString::from)).is_err());
    }
}
