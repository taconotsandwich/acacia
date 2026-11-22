use std::collections::{BTreeMap, BTreeSet};

use super::*;
use spirv::{BuiltIn, Decoration};

pub(super) fn lower(module: &mut Module, ids: &mut Ids) -> Result<(), String> {
    let definitions = definitions(module);
    let variables: BTreeSet<_> = module
        .annotations
        .iter()
        .filter_map(|item| match (item.class.opcode, item.operands.as_slice()) {
            (
                Op::Decorate,
                [
                    Operand::IdRef(variable),
                    Operand::Decoration(Decoration::BuiltIn),
                    Operand::BuiltIn(BuiltIn::SampleMask),
                ],
            ) => Some(*variable),
            _ => None,
        })
        .collect();
    let mut arrays = BTreeMap::new();
    let mut pointers = BTreeMap::new();
    let mut masks = BTreeMap::new();
    let mut declarations = Vec::new();
    for mut item in std::mem::take(&mut module.types_global_values) {
        if let Some(variable) = item.result_id.filter(|id| variables.contains(id)) {
            let pointer_id = item.result_type.ok_or("SampleMask has no pointer type")?;
            let (class, base) =
                pointer(&definitions[&pointer_id]).ok_or("SampleMask type is not a pointer")?;
            if definitions[&base].class.opcode == Op::TypeArray {
                declarations.push(item);
                continue;
            }
            if definitions[&base].class.opcode != Op::TypeInt
                || definitions[&base].operands[0] != Operand::LiteralBit32(32)
            {
                return Err("SampleMask must contain 32-bit integers".into());
            }
            let (zero, array) = *arrays.entry(base).or_insert_with(|| {
                let zero = ids.next();
                let one = ids.next();
                let array = ids.next();
                declarations.push(instruction(
                    Op::Constant,
                    Some(base),
                    Some(zero),
                    vec![Operand::LiteralBit32(0)],
                ));
                declarations.push(instruction(
                    Op::Constant,
                    Some(base),
                    Some(one),
                    vec![Operand::LiteralBit32(1)],
                ));
                declarations.push(instruction(
                    Op::TypeArray,
                    None,
                    Some(array),
                    vec![Operand::IdRef(base), Operand::IdRef(one)],
                ));
                (zero, array)
            });
            let array_pointer = *pointers.entry(pointer_id).or_insert_with(|| {
                let result = ids.next();
                declarations.push(instruction(
                    Op::TypePointer,
                    None,
                    Some(result),
                    vec![Operand::StorageClass(class), Operand::IdRef(array)],
                ));
                result
            });
            item.result_type = Some(array_pointer);
            if let Some(Operand::IdRef(initializer)) = item.operands.get_mut(1) {
                let composite = ids.next();
                declarations.push(instruction(
                    Op::ConstantComposite,
                    Some(array),
                    Some(composite),
                    vec![Operand::IdRef(*initializer)],
                ));
                *initializer = composite;
            }
            masks.insert(variable, (pointer_id, zero));
        }
        declarations.push(item);
    }
    module.types_global_values = declarations;

    // WGSL exposes one mask word; Vulkan represents that word as element zero.
    for function in &mut module.functions {
        for block in &mut function.blocks {
            let mut body = Vec::new();
            for mut item in std::mem::take(&mut block.instructions) {
                if matches!(item.class.opcode, Op::Load | Op::Store)
                    && let Operand::IdRef(variable) = item.operands[0]
                    && let Some(&(pointer, zero)) = masks.get(&variable)
                {
                    let element = ids.next();
                    body.push(instruction(
                        Op::AccessChain,
                        Some(pointer),
                        Some(element),
                        vec![Operand::IdRef(variable), Operand::IdRef(zero)],
                    ));
                    item.operands[0] = Operand::IdRef(element);
                }
                body.push(item);
            }
            block.instructions = body;
        }
    }
    Ok(())
}
