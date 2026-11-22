use std::collections::BTreeMap;

use ::spirv::{Op, StorageClass};
use rspirv::{
    binary::Assemble,
    dr::{Instruction, Module, Operand, load_words},
};

#[path = "spirv/sample_mask.rs"]
mod sample_mask;
#[path = "spirv/workgroup.rs"]
mod workgroup;

pub(super) fn legalize(words: &mut Vec<u32>) -> Result<(), String> {
    let mut module = load_words(words.as_slice()).map_err(|error| error.to_string())?;
    let mut ids = Ids(module
        .header
        .as_ref()
        .ok_or("SPIR-V header is missing")?
        .bound);
    sample_mask::lower(&mut module, &mut ids)?;
    workgroup::lower(&mut module, &mut ids)?;
    module
        .header
        .as_mut()
        .expect("loaded SPIR-V has a header")
        .bound = ids.0;
    *words = module.assemble();
    Ok(())
}

struct Ids(u32);

impl Ids {
    fn next(&mut self) -> u32 {
        let id = self.0;
        self.0 = id.checked_add(1).expect("SPIR-V result id overflows u32");
        id
    }
}

fn definitions(module: &Module) -> BTreeMap<u32, Instruction> {
    module
        .types_global_values
        .iter()
        .filter_map(|instruction| instruction.result_id.map(|id| (id, instruction.clone())))
        .collect()
}

fn pointer(definition: &Instruction) -> Option<(StorageClass, u32)> {
    match (definition.class.opcode, definition.operands.as_slice()) {
        (Op::TypePointer, [Operand::StorageClass(class), Operand::IdRef(base)]) => {
            Some((*class, *base))
        }
        _ => None,
    }
}

fn instruction(op: Op, ty: Option<u32>, id: Option<u32>, operands: Vec<Operand>) -> Instruction {
    Instruction::new(op, ty, id, operands)
}
