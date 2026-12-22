//! The launch values a process starts with, and the lines it prints for the
//! values it publishes while it runs.

use std::ffi::OsString;

use acacia_app::engine::{LaunchKey, LaunchValuesState, PublishedValue, parse_assignment};
use acacia_app::{LaunchValueError, LaunchValues};
use acacia_ecs::World;

/// Packed project data to use in place of the data discovered beside the
/// executable, when that directory exists.
pub(crate) const DATA_DIR: &str = "data.dir";
/// The world to start in, as `[build].startup_world` names one: the source
/// file, relative to the project. Unset means the world of the build. The
/// browser build ignores it, because whoever writes a link to the page chooses
/// its address.
pub(crate) const WORLD_STARTUP: &str = "world.startup";
/// The address remote inspection listens on. Unset means it does not run.
pub(crate) const INSPECT_LISTEN: &str = "inspect.listen";
/// The 64-character hex bearer token of remote inspection. Unset means a
/// generated one.
#[cfg(feature = "remote-inspection")]
pub(crate) const INSPECT_TOKEN: &str = "inspect.token";

/// The address of an `--inspect` that names none: loopback, any free port.
const DEFAULT_INSPECT_LISTEN: &str = "127.0.0.1:0";

/// The launch values of a process, from its environment and its command line.
/// An entry point passes `std::env::vars_os()` and `std::env::args_os()`; the
/// first argument is the program and is not read.
///
/// `--set <key>=<value>` and `--set=<key>=<value>` set a key. `--inspect
/// [<address>]` and `--inspect=<address>` set `inspect.listen`, by default to
/// any free loopback port. An argument is stronger than the environment and a
/// later argument than an earlier one. Any other argument is left alone.
///
/// An error names the key at most, because a value can be a secret.
pub fn launch_values(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    args: impl IntoIterator<Item = OsString>,
) -> Result<LaunchValues, LaunchValueError> {
    let mut values = LaunchValues::default();
    let state = LaunchValuesState::of_mut(&mut values);
    state.read_env(vars);
    let mut args = args.into_iter().skip(1).peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if text == "--set" {
            let assignment = args.next().unwrap_or_default();
            set(state, &assignment.to_string_lossy(), assignment.to_str().is_some())?;
        } else if let Some(assignment) = text.strip_prefix("--set=") {
            set(state, assignment, arg.to_str().is_some())?;
        } else if text == "--inspect" {
            let address = args.next_if(|next| !next.to_string_lossy().starts_with('-'));
            set_inspect_listen(state, &address.unwrap_or_default().to_string_lossy())?;
        } else if let Some(address) = text.strip_prefix("--inspect=") {
            set_inspect_listen(state, address)?;
        }
    }
    Ok(values)
}

/// Apply one `<key>=<value>` argument. `is_utf8` is whether the argument was
/// text to begin with: `assignment` is its lossy form, and a key that survived
/// the conversion leaves the value as the part that did not.
fn set(values: &mut LaunchValuesState, assignment: &str, is_utf8: bool) -> Result<(), LaunchValueError> {
    let (key, value) = parse_assignment(assignment)?;
    if !is_utf8 {
        return Err(LaunchValueError::NotUtf8 { key: key.to_string() });
    }
    values.set(key, value);
    Ok(())
}

fn set_inspect_listen(values: &mut LaunchValuesState, address: &str) -> Result<(), LaunchValueError> {
    let address = match address.trim() {
        "" => DEFAULT_INSPECT_LISTEN,
        address => address,
    };
    values.set(LaunchKey::new(INSPECT_LISTEN)?, address);
    Ok(())
}

/// The launch values of a process that has a launch file in place of a command
/// line: one `<key>=<value>` a line, trimmed, stronger than the environment. A
/// blank value means unset, so it leaves the variable in place. A malformed
/// line is skipped, and the warning gives its number only, because the line
/// can hold a secret.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn launch_file_values(vars: impl IntoIterator<Item = (OsString, OsString)>, contents: &str) -> LaunchValues {
    let mut values = LaunchValues::default();
    let state = LaunchValuesState::of_mut(&mut values);
    state.read_env(vars);
    for (index, line) in contents.lines().map(str::trim).enumerate() {
        if line.is_empty() {
            continue;
        }
        match parse_assignment(line) {
            Ok((key, value)) => match value.trim() {
                "" => {}
                value => state.set(key, value),
            },
            Err(_) => tracing::warn!(
                "skipped line {} of the launch file: it is no `<key>=<value>`",
                index + 1
            ),
        }
    }
    values
}

/// The value of `key`, trimmed. A blank value means unset.
pub(crate) fn launch_value<'a>(values: &'a LaunchValues, key: &str) -> Option<&'a str> {
    values.get(key).map(str::trim).filter(|value| !value.is_empty())
}

/// Print the values published since the last call, one line each.
pub(crate) fn print_published(world: &mut World) {
    for published in take_published(world) {
        print_line(&published);
    }
}

/// The values published since the last call, in publish order. A frame that
/// published nothing only reads the resource.
fn take_published(world: &mut World) -> Vec<PublishedValue> {
    if !world
        .get_resource::<LaunchValues>()
        .is_some_and(|values| LaunchValuesState::of(&values).has_published())
    {
        return Vec::new();
    }
    LaunchValuesState::of_mut(world.resource_mut::<LaunchValues>())
        .drain_published()
        .collect()
}

/// A supervisor may close the stream while the process runs on, and `println!`
/// would panic then.
#[cfg(not(target_os = "android"))]
fn print_line(published: &PublishedValue) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout().lock(), "{published}");
}

/// Android discards standard output, so the line goes to its log.
#[cfg(target_os = "android")]
fn print_line(published: &PublishedValue) {
    tracing::info!("{published}");
}

#[cfg(test)]
#[path = "tests/launch.rs"]
mod tests;
