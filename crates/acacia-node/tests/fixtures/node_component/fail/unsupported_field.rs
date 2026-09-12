use acacia_node::NodeComponent;

struct Widget;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.unsupported", category = Physics)]
struct Invalid {
    value: Widget,
}

fn main() {}
