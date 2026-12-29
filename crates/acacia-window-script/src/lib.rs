//! The Rust script surface of the window package: [`Window`], the twin of
//! C# `Acacia.Engine.Window.Window`, over the window resources that
//! `acacia-window` owns, and [`Cursor`], the twin of C# `Cursor`, which
//! under the `input` feature asks the input system for the pointer's shape
//! and custom cursor picture.
#![forbid(unsafe_code)]

mod cursor;
pub mod script;
mod window;

#[cfg(feature = "input")]
pub use acacia_input::CursorError;
pub use cursor::Cursor;
pub use window::Window;
