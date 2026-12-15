use std::fmt;

use clap::Parser;

#[derive(Debug)]
pub enum ParseArgsError {
    UnexpectedDash { command: String },
    Clap { command: String, source: clap::Error },
}

impl fmt::Display for ParseArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedDash { command } => write!(f, "{command}: unexpected argument '-' found"),
            Self::Clap { command, source } => {
                let rendered = source.to_string();
                let first_line = rendered.lines().next().unwrap_or("invalid arguments");
                let detail = first_line.strip_prefix("error: ").unwrap_or(first_line);
                write!(f, "{command}: {detail}")
            }
        }
    }
}

impl std::error::Error for ParseArgsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Clap { source, .. } => Some(source),
            Self::UnexpectedDash { .. } => None,
        }
    }
}

pub fn prepare_clap_args(args: &[String], value_options: &[&str]) -> Vec<String> {
    let mut prepared = Vec::with_capacity(args.len());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {}
            "-h" => prepared.push("--help".to_string()),
            option if value_options.contains(&option) => {
                if let Some(value) = args.next() {
                    prepared.push(format!("{option}={value}"));
                } else {
                    prepared.push(arg.clone());
                }
            }
            _ => prepared.push(arg.clone()),
        }
    }
    prepared
}

pub fn parse_clap<P: Parser>(command: &str, args: &[String]) -> Result<P, ParseArgsError> {
    if args.iter().any(|arg| arg == "-") {
        return Err(ParseArgsError::UnexpectedDash {
            command: command.to_owned(),
        });
    }
    P::try_parse_from(std::iter::once(command).chain(args.iter().map(String::as_str))).map_err(|source| {
        ParseArgsError::Clap {
            command: command.to_owned(),
            source,
        }
    })
}
