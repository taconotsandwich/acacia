use super::*;
use spirv::Decoration;
use std::collections::BTreeSet;

struct Types<'a> {
    definitions: BTreeMap<u32, Instruction>,
    clones: BTreeMap<u32, u32>,
    explicit_layout: BTreeSet<u32>,
    ids: &'a mut Ids,
}

impl Types<'_> {
    fn clone_aggregate(
        &mut self,
        ty: u32,
        declarations: &mut Vec<Instruction>,
    ) -> Result<u32, String> {
        if let Some(&clone) = self.clones.get(&ty) {
            return Ok(clone);
        }
        let mut item = self.definitions[&ty].clone();
        let original_operands = item.operands.clone();
        match item.class.opcode {
            Op::TypeArray => {
                let base = item.operands[0].unwrap_id_ref();
                item.operands[0] = Operand::IdRef(self.clone_aggregate(base, declarations)?);
            }
            Op::TypeStruct => {
                for member in &mut item.operands {
                    *member =
                        Operand::IdRef(self.clone_aggregate(member.unwrap_id_ref(), declarations)?);
                }
            }
            Op::TypeRuntimeArray => {
                return Err("runtime arrays cannot be stored in workgroup memory".into());
            }
            _ => return Ok(ty),
        }
        if !self.explicit_layout.contains(&ty) && item.operands == original_operands {
            self.clones.insert(ty, ty);
            return Ok(ty);
        }
        let clone = self.ids.next();
        item.result_id = Some(clone);
        // The clone has implicit workgroup layout; the original keeps all
        // storage/uniform layout decorations for its other users.
        self.clones.insert(ty, clone);
        self.definitions.insert(clone, item.clone());
        declarations.push(item);
        Ok(clone)
    }

    fn pointee(&self, value: u32, values: &BTreeMap<u32, u32>) -> Result<u32, String> {
        let ty = values
            .get(&value)
            .ok_or("SPIR-V pointer has no result type")?;
        pointer(&self.definitions[ty])
            .map(|(_, base)| base)
            .ok_or_else(|| "SPIR-V memory operand is not a pointer".into())
    }

    fn members(&self, ty: u32) -> Result<Vec<u32>, String> {
        let item = &self.definitions[&ty];
        match item.class.opcode {
            Op::TypeStruct => Ok(item.operands.iter().map(Operand::unwrap_id_ref).collect()),
            Op::TypeArray => {
                let base = item.operands[0].unwrap_id_ref();
                let length = item.operands[1].unwrap_id_ref();
                let constant = &self.definitions[&length];
                match (constant.class.opcode, constant.operands.as_slice()) {
                    (Op::Constant, [Operand::LiteralBit32(length)]) => {
                        Ok(vec![base; *length as usize])
                    }
                    _ => Err("workgroup array length must be a resolved 32-bit constant".into()),
                }
            }
            _ => Err("workgroup aggregate conversion requires matching composite types".into()),
        }
    }

    fn convert(
        &mut self,
        body: &mut Vec<Instruction>,
        value: u32,
        from: u32,
        to: u32,
        target: Option<u32>,
    ) -> Result<u32, String> {
        if from == to {
            if let Some(target) = target {
                body.push(instruction(
                    Op::CopyObject,
                    Some(to),
                    Some(target),
                    vec![Operand::IdRef(value)],
                ));
                return Ok(target);
            }
            return Ok(value);
        }
        let source_members = self.members(from)?;
        let target_members = self.members(to)?;
        if source_members.len() != target_members.len() {
            return Err("workgroup aggregate conversion changes the member count".into());
        }
        let mut members = Vec::with_capacity(source_members.len());
        for (index, (source, target)) in source_members.into_iter().zip(target_members).enumerate()
        {
            let member = self.ids.next();
            body.push(instruction(
                Op::CompositeExtract,
                Some(source),
                Some(member),
                vec![
                    Operand::IdRef(value),
                    Operand::LiteralBit32(u32::try_from(index).expect("composite index fits u32")),
                ],
            ));
            members.push(Operand::IdRef(
                self.convert(body, member, source, target, None)?,
            ));
        }
        let result = target.unwrap_or_else(|| self.ids.next());
        body.push(instruction(
            Op::CompositeConstruct,
            Some(to),
            Some(result),
            members,
        ));
        Ok(result)
    }

    fn rewrite(
        &mut self,
        item: &mut Instruction,
        values: &BTreeMap<u32, u32>,
        body: &mut Vec<Instruction>,
    ) -> Result<(), String> {
        match item.class.opcode {
            Op::Load => {
                let pointer = item.operands[0].unwrap_id_ref();
                let from = self.pointee(pointer, values)?;
                let to = item.result_type.expect("OpLoad has a result type");
                if from != to {
                    let result = item.result_id.expect("OpLoad has a result id");
                    let loaded = self.ids.next();
                    item.result_type = Some(from);
                    item.result_id = Some(loaded);
                    body.push(item.clone());
                    self.convert(body, loaded, from, to, Some(result))?;
                    return Ok(());
                }
            }
            Op::Store => {
                let pointer = item.operands[0].unwrap_id_ref();
                let value = item.operands[1].unwrap_id_ref();
                let from = values[&value];
                let to = self.pointee(pointer, values)?;
                if from != to {
                    item.operands[1] = Operand::IdRef(self.convert(body, value, from, to, None)?);
                }
            }
            Op::CopyMemory => {
                let target = item.operands[0].unwrap_id_ref();
                let source = item.operands[1].unwrap_id_ref();
                let from = self.pointee(source, values)?;
                let to = self.pointee(target, values)?;
                if from != to {
                    if item.operands.len() != 2 {
                        return Err(
                            "workgroup aggregate CopyMemory has unexpected memory operands".into(),
                        );
                    }
                    let loaded = self.ids.next();
                    body.push(instruction(
                        Op::Load,
                        Some(from),
                        Some(loaded),
                        vec![Operand::IdRef(source)],
                    ));
                    let value = self.convert(body, loaded, from, to, None)?;
                    body.push(instruction(
                        Op::Store,
                        None,
                        None,
                        vec![Operand::IdRef(target), Operand::IdRef(value)],
                    ));
                    return Ok(());
                }
            }
            _ => {}
        }
        body.push(item.clone());
        Ok(())
    }
}

pub(super) fn lower(module: &mut Module, ids: &mut Ids) -> Result<(), String> {
    let mut types = Types {
        definitions: definitions(module),
        clones: BTreeMap::new(),
        explicit_layout: explicit_layout_types(module),
        ids,
    };
    let mut declarations = Vec::new();
    for mut item in std::mem::take(&mut module.types_global_values) {
        if let Some((StorageClass::Workgroup, base)) = pointer(&item) {
            let clone = types.clone_aggregate(base, &mut declarations)?;
            item.operands[1] = Operand::IdRef(clone);
            types
                .definitions
                .insert(item.result_id.expect("type has an id"), item.clone());
        }
        if item.class.opcode == Op::Variable
            && let Some(pointer_type) = item.result_type
            && let Some((StorageClass::Workgroup, base)) =
                pointer(&types.definitions[&pointer_type])
            && let Some(Operand::IdRef(initializer)) = item.operands.get(1)
            && types.definitions[initializer].result_type != Some(base)
        {
            if types.definitions[initializer].class.opcode != Op::ConstantNull {
                return Err("workgroup initializer must be the zero-initialized aggregate".into());
            }
            let initialized = types.ids.next();
            declarations.push(instruction(
                Op::ConstantNull,
                Some(base),
                Some(initialized),
                Vec::new(),
            ));
            item.operands[1] = Operand::IdRef(initialized);
        }
        declarations.push(item);
    }
    module.types_global_values = declarations;
    let values: BTreeMap<_, _> = module
        .all_inst_iter()
        .filter_map(|item| item.result_id.zip(item.result_type))
        .collect();
    for function in &mut module.functions {
        for block in &mut function.blocks {
            let mut body = Vec::new();
            for mut item in std::mem::take(&mut block.instructions) {
                types.rewrite(&mut item, &values, &mut body)?;
            }
            block.instructions = body;
        }
    }
    Ok(())
}

fn explicit_layout_types(module: &Module) -> BTreeSet<u32> {
    module
        .annotations
        .iter()
        .filter_map(|item| match (item.class.opcode, item.operands.as_slice()) {
            (
                Op::Decorate,
                [
                    Operand::IdRef(ty),
                    Operand::Decoration(
                        Decoration::ArrayStride | Decoration::Block | Decoration::BufferBlock,
                    ),
                    ..,
                ],
            ) => Some(*ty),
            (
                Op::MemberDecorate,
                [
                    Operand::IdRef(ty),
                    _,
                    Operand::Decoration(
                        Decoration::Offset
                        | Decoration::MatrixStride
                        | Decoration::RowMajor
                        | Decoration::ColMajor,
                    ),
                    ..,
                ],
            ) => Some(*ty),
            _ => None,
        })
        .collect()
}
