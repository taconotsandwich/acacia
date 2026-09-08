//! The editor's play child binary: the command line in `acacia_play_child`,
//! served by the editor's live runtime backend.
//!
//! Everything it does lives in the library, so a generated per-project child
//! image is these same three lines plus the project's script crates.

fn main() -> std::process::ExitCode {
    acacia_play_child::main()
}
