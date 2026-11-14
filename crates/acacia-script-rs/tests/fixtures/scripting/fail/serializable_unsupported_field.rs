use acacia_script_rs::serializable;

#[derive(Default)]
struct Widget;

#[serializable]
#[derive(Default)]
struct Panel {
    widget: Widget,
}

fn main() {}
