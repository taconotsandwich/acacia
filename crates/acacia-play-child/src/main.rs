//! The editor's play child binary: the command line in `acacia_play_child`,
//! served by the editor's live runtime backend as a game's client.
//!
//! Everything it does lives in the library, so a generated per-project child
//! image is this same `main` with the image's own role and packages, plus the
//! project's script crates.

use acacia_play_child::{PlayImage, package_editors::LINKED_PACKAGES};

fn main() -> std::process::ExitCode {
    // SAFETY: this is the process's `main`, and no thread has started.
    unsafe { acacia_play_child::main(PlayImage::Client(LINKED_PACKAGES)) }
}
