use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.role", category = Physics, role = Host)]
struct Invalid {
    value: f32,
}

fn main() {}
