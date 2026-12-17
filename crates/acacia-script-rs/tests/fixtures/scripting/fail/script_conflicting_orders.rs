use acacia_script_rs::script::script;

#[script(execution_order(1), execution_order(-1))]
struct Invalid;

fn main() {}
