use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.field", category = Physics)]
struct Invalid {
    #[node_component(group = MissingAdapter, default = 1.0)]
    value: f32,
}

fn main() {}
