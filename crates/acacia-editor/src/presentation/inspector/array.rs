pub struct ArrayActions {
    pub structure: bool,
    pub move_up: bool,
    pub count_label: String,
}

impl ArrayActions {
    pub fn new(index: i32, fixed: bool, editable: bool, value: &str) -> Self {
        Self {
            structure: index >= 0 && !fixed,
            move_up: editable && index > 0 && !fixed,
            count_label: format!(
                "{value} {}",
                if value == "1" { "element" } else { "elements" }
            ),
        }
    }
}
