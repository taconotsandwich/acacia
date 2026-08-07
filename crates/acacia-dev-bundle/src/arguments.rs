use clap::Parser;

pub(crate) fn prepare_clap_args(args: &[String], value_options: &[&str]) -> Vec<String> {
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

pub(crate) fn parse_clap<P: Parser>(command: &str, args: &[String]) -> Result<P, String> {
    if args.iter().any(|arg| arg == "-") {
        return Err(format!("{command}: unexpected argument '-' found"));
    }
    P::try_parse_from(std::iter::once(command).chain(args.iter().map(String::as_str)))
        .map_err(|error| concise_clap_error(command, error))
}

fn concise_clap_error(command: &str, error: clap::Error) -> String {
    let rendered = error.to_string();
    let first_line = rendered.lines().next().unwrap_or("invalid arguments");
    let detail = first_line.strip_prefix("error: ").unwrap_or(first_line);
    format!("{command}: {detail}")
}
