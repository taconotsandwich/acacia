use acacia_script_rs::script::script;

#[script(execution_order(1 + 2))]
struct Invalid;

fn main() {}
