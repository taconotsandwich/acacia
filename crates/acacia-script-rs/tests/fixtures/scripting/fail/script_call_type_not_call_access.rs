use acacia_script_rs::script::script;

struct NotACall;

#[script(access(call_read(NotACall)))]
#[derive(Clone, Default)]
struct Invalid;

fn main() {}
