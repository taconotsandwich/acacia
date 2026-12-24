use acacia_editor_rs::overlay;

#[overlay(id = " ")]
struct Blank;

#[overlay(id = "generic")]
struct Generic<T>(T);

#[overlay(title = "No Id")]
struct NoId;

#[overlay(id = "mode", mode = "World")]
struct Mode;

fn main() {}
