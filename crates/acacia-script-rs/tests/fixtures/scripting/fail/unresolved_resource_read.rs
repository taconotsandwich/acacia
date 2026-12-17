use acacia_script_rs::script::script;

#[script(access(resource_read(MissingType)))]
#[derive(Clone, Default)]
struct Invalid;

fn main() {}
