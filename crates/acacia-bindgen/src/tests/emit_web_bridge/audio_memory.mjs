import assert from "node:assert/strict";

for (const leftShared of [false, true]) {
    for (const rightShared of [false, true]) {
        const left = new WebAssembly.Memory(leftShared ? { initial: 2, maximum: 32, shared: true } : { initial: 2 });
        const right = new WebAssembly.Memory({ initial: 2, maximum: 32, shared: rightShared });
        const copy = createAcaciaAudioMemoryBridge(left, right);
        let source = new Uint8Array(left.buffer);
        let target = new Uint8Array(right.buffer);
        for (let i = 0; i < source.length; i++) source[i] = (i * 17 + 3) % 251;
        for (const bytes of [0, 1, 7, 8, 9, 15, 16, 63, 64, 255, 4096, 65536]) {
            for (let alignment = 0; alignment < 8; alignment++) {
                target.fill(0xff);
                const start = 11 + alignment;
                copy.toManaged(19, start, bytes);
                assert.deepEqual(target.subarray(19, 19 + bytes), source.subarray(start, start + bytes));
                assert.equal(target[18], 0xff);
                assert.equal(target[19 + bytes], 0xff);
                source.fill(0x71, 50000, 50000 + bytes);
                copy.toRust(50000, 19, bytes);
                assert.deepEqual(source.subarray(50000, 50000 + bytes), target.subarray(19, 19 + bytes));
            }
        }
        target.fill(0x3f);
        for (const [dst, src, len] of [[0, 131071, 2], [131071, 0, 2], [0, 0xfffffff8, 16], [0xfffffff8, 0, 16], [0, 0, 0xffffffff]]) {
            assert.throws(() => copy.toManaged(dst, src, len), WebAssembly.RuntimeError);
            assert(target.every(byte => byte === 0x3f));
        }
        copy.toManaged(131072, 131072, 0);
        left.grow(4);
        right.grow(3);
        source = new Uint8Array(left.buffer);
        target = new Uint8Array(right.buffer);
        source.fill(0x59, 300000, 304099);
        copy.toManaged(200003, 300000, 4099);
        assert(target.subarray(200003, 204102).every(byte => byte === 0x59));
        target.fill(0x82, 310000, 314001);
        copy.toRust(340001, 310000, 4001);
        assert(source.subarray(340001, 344002).every(byte => byte === 0x82));
    }
}

const single = new WebAssembly.Memory({ initial: 1 });
assert.throws(() => createAcaciaAudioMemoryBridge(single, single), /separate/);
assert.throws(() => createAcaciaAudioMemoryBridge(single, {}), /separate/);
