use std::{env, ffi::OsString, fs, path::Path, process::Command};

const COMMAND_LIMIT: usize = 32_767;

// Cargo retries oversized Windows compiler commands with response files.
// sccache 0.19.0 expands them but does not repack its compiler invocations.
fn needs_direct_compiler(args: &[OsString], mut read: impl FnMut(&Path) -> Option<String>) -> bool {
    let Some(compiler) = args.first() else {
        return false;
    };
    let Some(name) = Path::new(compiler)
        .file_stem()
        .and_then(|name| name.to_str())
    else {
        return false;
    };
    if !name.eq_ignore_ascii_case("rustc") && !name.eq_ignore_ascii_case("clippy-driver") {
        return false;
    }
    let mut response_file = false;
    let mut size = 1usize;
    for arg in args {
        let value = arg.to_string_lossy();
        if let Some(path) = value.strip_prefix('@') {
            let Some(contents) = read(Path::new(path)) else {
                return false;
            };
            response_file = true;
            for line in contents
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
            {
                size = size.saturating_add(quoted_bound(line));
            }
        } else {
            size = size.saturating_add(quoted_bound(&value));
        }
    }
    response_file && size >= COMMAND_LIMIT
}

fn quoted_bound(value: &str) -> usize {
    // At most every UTF-16 unit needs escaping, plus quotes and a separator.
    value
        .encode_utf16()
        .count()
        .saturating_mul(2)
        .saturating_add(3)
}

fn main() {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let direct = needs_direct_compiler(&args, |path| fs::read_to_string(path).ok());
    let result = if direct {
        Command::new(&args[0]).args(&args[1..]).status()
    } else {
        let Some(real) = env::var_os("ACACIA_SCCACHE_REAL") else {
            eprintln!("sccache guard: ACACIA_SCCACHE_REAL must name the upstream executable");
            std::process::exit(2);
        };
        Command::new(real).args(&args).status()
    };
    match result {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("sccache guard: {error}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
#[path = "sccache-windows-tests.rs"]
mod tests;
