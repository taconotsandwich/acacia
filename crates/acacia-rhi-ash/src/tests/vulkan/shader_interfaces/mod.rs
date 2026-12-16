use super::*;

fn payload(instruction: &[u32]) -> Vec<u8> {
    [0x0723_0203, 0x0001_0300, 0, 2, 0]
        .into_iter()
        .chain(instruction.iter().copied())
        .flat_map(u32::to_le_bytes)
        .collect()
}

#[test]
fn component_decorations_are_rejected_on_variables_and_members() {
    let decorate = payload(&[
        (4 << 16) | spirv::Op::Decorate as u32,
        1,
        spirv::Decoration::Component as u32,
        0,
    ]);
    let member_decorate = payload(&[
        (5 << 16) | spirv::Op::MemberDecorate as u32,
        1,
        0,
        spirv::Decoration::Component as u32,
        0,
    ]);
    let location = payload(&[
        (4 << 16) | spirv::Op::Decorate as u32,
        1,
        spirv::Decoration::Location as u32,
        0,
    ]);

    for bytes in [&decorate, &member_decorate] {
        let RhiError::ShaderRejected(source) = reject_component_decorations(bytes).unwrap_err() else {
            panic!("expected ShaderRejected");
        };
        assert!(matches!(
            source.downcast_ref::<AshShaderError>(),
            Some(AshShaderError::UnsupportedComponentDecoration)
        ));
    }
    assert!(reject_component_decorations(&location).is_ok());
}
