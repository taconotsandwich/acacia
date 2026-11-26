//! C# scripts in an in-process Play session of a 3D project, reading the
//! input the editor sends and the window the session plays in. Each test
//! starts CoreCLR, which is process-global, so each runs alone.

// Play input reaches the game through the input package editor's play
// session extension, and the window it plays in through the window package
// editor's, each only once its crate is linked.
extern crate acacia_input_editor;
extern crate acacia_window_editor;

mod input_injection;
mod managed_project;
mod runtime_api_probe;
