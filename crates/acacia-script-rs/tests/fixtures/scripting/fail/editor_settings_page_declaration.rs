use acacia_script_rs::script::editor::settings_page;

#[settings_page("Project//Acme")]
struct EmptySegment;

#[settings_page("Project/Acme", scope = "player")]
struct PlayerScope;

#[settings_page("Project/Notes", keywords = ["notes", " "])]
struct BlankKeyword;

#[settings_page(scope = "user")]
struct NoPath;

#[settings_page("Project/Generic")]
struct Generic<T>(T);

fn main() {}
