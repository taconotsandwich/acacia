use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.unknown", category = Physics, unknown = "value")]
struct Invalid {
    value: f32,
}

fn main() {}
