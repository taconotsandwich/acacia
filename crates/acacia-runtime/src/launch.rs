//! The launch values a process starts with, and the lines it prints for the
//! values it publishes while it runs.

#[cfg(not(target_arch = "wasm32"))]
use std::ffi::OsString;

use acacia_app::LaunchValues;
use acacia_app::engine::{LaunchKey, LaunchValuesState, PublishedValue};
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::{LaunchValueError, engine::parse_assignment};
use acacia_ecs::World;

/// Packed project data to use in place of the data discovered beside the
/// executable, when that directory exists.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const DATA_DIR: &str = "data.dir";
/// The world to start in, as `[build].startup_world` names one: the source
/// file, relative to the project. Unset means the world of the build. The
/// browser build ignores it, because whoever writes a link to the page chooses
/// its address.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const WORLD_STARTUP: &str = "world.startup";
/// What a client shows its game in: `window`, also when unset, or `headless`
/// for none, as [`PlayerOutput::Headless`](crate::PlayerOutput::Headless) is.
/// A dedicated server ignores it, and so does the browser build, whose page a
/// headless browser shows like any other.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const INSTANCE_VIEW: &str = "instance.view";
/// The address remote inspection listens on. Unset means it does not run.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const INSPECT_LISTEN: &str = "inspect.listen";
/// The path on the page's own host at which a player in a browser reaches the
/// inspection relay. Unset means remote inspection does not run.
#[cfg(all(feature = "remote-inspection", any(test, target_arch = "wasm32")))]
pub(crate) const INSPECT_CONNECT: &str = "inspect.connect";
/// The 64-character hex bearer token of remote inspection. Unset means a
/// generated one, except in a browser, where a client could not learn it.
#[cfg(feature = "remote-inspection")]
pub(crate) const INSPECT_TOKEN: &str = "inspect.token";

/// The address of an `--inspect` that names none: loopback, any free port.
#[cfg(not(target_arch = "wasm32"))]
const DEFAULT_INSPECT_LISTEN: &str = "127.0.0.1:0";

/// The launch values of a process, from its environment and its command line.
/// An entry point passes `std::env::vars_os()` and `std::env::args_os()`; the
/// first argument is the program and is not read.
///
/// `--set <key>=<value>` and `--set=<key>=<value>` set a key. `--inspect
/// [<address>]` and `--inspect=<address>` set `inspect.listen`, by default to
/// any free loopback port. An argument is stronger than the environment and a
/// later argument than an earlier one. Any other argument is left alone.
/// `[launch]` in acacia.toml is weaker than both and is not among these:
/// [`build_app`](crate::build_app) adds it once `data.dir` has led it to the
/// packed project.
///
/// An error names the key at most, because a value can be a secret.
#[cfg(not(target_arch = "wasm32"))]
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
#[cfg(not(target_arch = "wasm32"))]
fn set(values: &mut LaunchValuesState, assignment: &str, is_utf8: bool) -> Result<(), LaunchValueError> {
    let (key, value) = parse_assignment(assignment)?;
    if !is_utf8 {
        return Err(LaunchValueError::NotUtf8 { key: key.to_string() });
    }
    values.set(key, value);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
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

/// The launch values of a web page, from its address: every query parameter
/// whose name is a launch key, such as
/// `?net.connect=wss%3A%2F%2Fexample.com%2Facacia&instance.name=player-2`. A
/// value is percent-encoded UTF-8 in which `+` is a space, the later of two
/// parameters with one key counts, and any other parameter is left alone.
///
/// Whoever wrote the link that opened the page chose these values, not the
/// player and not the site, so a game must not treat them as trusted.
///
/// A value that cannot be decoded is skipped. The warning names the key only,
/// because a value can be a secret.
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn page_launch_values(address: &str) -> LaunchValues {
    let mut values = LaunchValues::default();
    let state = LaunchValuesState::of_mut(&mut values);
    let address = address.split_once('#').map_or(address, |(address, _)| address);
    let query = address.split_once('?').map_or("", |(_, query)| query);
    for parameter in query.split('&') {
        let (name, value) = parameter.split_once('=').unwrap_or((parameter, ""));
        let Ok(key) = LaunchKey::new(name) else {
            continue;
        };
        match decode_query_component(value) {
            Some(value) => state.set(key, value),
            None => {
                tracing::warn!("skipped launch key `{key}` of the page address: its value is no percent-encoded UTF-8")
            }
        }
    }
    values
}

/// The text a query component encodes: `%XX` is a byte and `+` a space. `None`
/// for a `%` without two hex digits and for bytes that are not UTF-8.
#[cfg(any(test, target_arch = "wasm32"))]
fn decode_query_component(raw: &str) -> Option<String> {
    fn hex_nibble(digit: Option<u8>) -> Option<u8> {
        char::from(digit?).to_digit(16).map(|nibble| nibble as u8)
    }

    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        decoded.push(match byte {
            b'+' => b' ',
            b'%' => (hex_nibble(bytes.next())? << 4) | hex_nibble(bytes.next())?,
            byte => byte,
        });
    }
    String::from_utf8(decoded).ok()
}

/// Put the launch values a build packed, `[launch]` in acacia.toml, under the
/// ones the process already has. A key that is set keeps its value, also a
/// blank one, which is how a start turns a packed value off.
///
/// Every player calls this as soon as it has its config, before anything but
/// [`DATA_DIR`] is read.
pub(crate) fn add_packed_launch_values(values: &mut LaunchValues, packed: &[(LaunchKey, String)]) {
    let state = LaunchValuesState::of_mut(values);
    for (key, value) in packed {
        state.set_if_unset(key.clone(), value.as_str());
    }
}

/// The value of `key`, trimmed. A blank value means unset.
#[cfg(any(not(target_arch = "wasm32"), feature = "remote-inspection"))]
pub(crate) fn launch_value<'a>(values: &'a LaunchValues, key: &str) -> Option<&'a str> {
    values.get(key).map(str::trim).filter(|value| !value.is_empty())
}

/// Whether [`INSTANCE_VIEW`] asks for a client without a window.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(crate) fn is_headless(values: &LaunchValues) -> bool {
    launch_value(values, INSTANCE_VIEW) == Some("headless")
}

/// Where the frames of a client started with `values` go, by [`INSTANCE_VIEW`].
/// `runs_headless` is whether the platform has a client without a window.
#[cfg(all(not(target_arch = "wasm32"), not(feature = "server")))]
pub(crate) fn player_output(values: &LaunchValues, runs_headless: bool) -> Result<crate::PlayerOutput, String> {
    use crate::PlayerOutput;
    match launch_value(values, INSTANCE_VIEW) {
        None | Some("window") => Ok(PlayerOutput::Window),
        Some("headless") if runs_headless => Ok(PlayerOutput::Headless),
        Some("headless") => Err(format!(
            "{INSTANCE_VIEW}: must be `window`, because this platform has no `headless` client"
        )),
        Some(_) => Err(format!("{INSTANCE_VIEW}: must be `window` or `headless`")),
    }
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
#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
fn print_line(published: &PublishedValue) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout().lock(), "{published}");
}

/// Android discards standard output, so the line goes to its log.
#[cfg(target_os = "android")]
fn print_line(published: &PublishedValue) {
    tracing::info!("{published}");
}

/// A page has no standard output, so the line goes to the browser console.
#[cfg(target_arch = "wasm32")]
fn print_line(published: &PublishedValue) {
    web_sys::console::log_1(&published.to_string().into());
}

#[cfg(test)]
#[path = "tests/launch.rs"]
mod tests;
