use acacia_script_rs::script::{script, ScriptCtx, Update};

struct WrongType;

#[script(access(event_read(WrongType)))]
#[derive(Clone, Default)]
struct Invalid;

impl Update for Invalid {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        let _ = ctx.events::<WrongType>();
    }
}

fn main() {}
