use super::{validate_catalog, CargoInventory, Step};

impl CargoInventory {
    pub(crate) fn validate_generated_breadth_steps(&self, steps: &[Step]) -> Result<(), String> {
        let errors = validate_catalog(self, steps);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "generated breadth policy mismatches Cargo metadata:\n{}",
                errors.join("\n")
            ))
        }
    }
}
