use acacia_script_rs::script::script;

#[script(access(event_read(MissingType)))]
#[derive(Clone, Default)]
struct Invalid;

fn main() {}
