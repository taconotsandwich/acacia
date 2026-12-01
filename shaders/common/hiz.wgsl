// common/hiz.wgsl - Shared flattened HiZ pyramid mip dimensions and offsets

fn hiz_mip_dims(base: vec2<u32>, mip: u32) -> vec2<u32> {
    return max(base >> vec2<u32>(mip), vec2<u32>(1u));
}

fn hiz_mip_offset(base: vec2<u32>, mip: u32) -> u32 {
    var offset = 0u;
    for (var i = 0u; i < mip; i = i + 1u) {
        let dims = hiz_mip_dims(base, i);
        offset = offset + dims.x * dims.y;
    }
    return offset;
}
