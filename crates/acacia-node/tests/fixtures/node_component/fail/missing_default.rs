use acacia_node::NodeComponent;

struct Widget;

#[derive(NodeComponent)]
#[node_component(key = "diagnostics.default", category = Physics)]
struct Invalid {
    #[node_component(skip)]
    transient: Widget,
}

fn main() {}
