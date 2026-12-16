use acacia_script_rs::script::serializable;

#[derive(Default)]
struct Widget;

#[serializable]
#[derive(Default)]
struct Panel {
    widget: Widget,
}

fn main() {}
