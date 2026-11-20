use super::*;
use acacia_rhi::{PipelineConstant, PipelineConstantValue};

#[test]
fn specialization_keys_preserve_float_bits_and_types() {
    let bits = |value| constant_bits(&[PipelineConstant { id: 7, value }]);
    assert!(bits(PipelineConstantValue::F16(0x0000)) != bits(PipelineConstantValue::F16(0x8000)));
    assert!(bits(PipelineConstantValue::F16(0x3c00)) != bits(PipelineConstantValue::F16(0x3c01)));
    assert!(bits(PipelineConstantValue::F32(0.0)) != bits(PipelineConstantValue::F32(-0.0)));
    assert!(bits(PipelineConstantValue::F16(0x3c00)) != bits(PipelineConstantValue::F32(1.0)));
    assert!(bits(PipelineConstantValue::F16(0x3c00)) == bits(PipelineConstantValue::F16(0x3c00)));
}
