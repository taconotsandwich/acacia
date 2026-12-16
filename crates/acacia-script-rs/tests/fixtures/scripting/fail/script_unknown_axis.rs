use acacia_script_rs::script::script;

#[script(access(event_write(Hit)))]
struct Invalid;

fn main() {}
