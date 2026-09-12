use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.classification", category = Physics, classification = runtime)]
struct Invalid {
    value: f32,
}

fn main() {}
