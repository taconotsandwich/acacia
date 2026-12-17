use acacia_script_rs::script::script;

#[script(access(read()))]
struct Invalid;

fn main() {}
