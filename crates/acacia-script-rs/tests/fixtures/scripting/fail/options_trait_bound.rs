use acacia_script_rs::script::{options, serializable, OptionsType, ScriptCtx};

#[options]
#[serializable(name = "Diagnostics.AudioOptions")]
#[derive(Clone, Default)]
struct AudioOptions {
    volume: f32,
}

#[serializable(name = "Diagnostics.CampaignSave")]
#[derive(Clone, Default)]
struct CampaignSave {
    level: i32,
}

fn read<T: OptionsType>(ctx: &ScriptCtx<'_>) -> T {
    ctx.options().get::<T>().unwrap_or_default()
}

fn update(ctx: &ScriptCtx<'_>) {
    let _audio: AudioOptions = read(ctx);
    let _ = ctx.options().get::<CampaignSave>();
}

fn main() {
    let _ = update;
}
