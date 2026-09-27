function copyBorrowedTree(bridge, name, fields, managed, native, count, stride, heap, allocations) {
  if (fields.length === 0) return;
  const view = new DataView(heap.buffer, heap.byteOffset, heap.byteLength);
  for (let index = 0; index < count; index++) {
    for (const field of fields) {
      const source = managed + index * stride;
      const target = native + index * stride;
      const pointer = view.getUint32(source + field.pointerOffset, true);
      const length = field.lengthOffset === null
        ? (pointer === 0 ? 0 : 1) : view.getUint32(source + field.lengthOffset, true);
      const bytes = length * field.size;
      let copied = 0;
      if (bytes > 0) {
        if (pointer === 0 || pointer > heap.length || bytes > heap.length - pointer) {
          throw new Error(`Invalid borrowed memory in ${name}`);
        }
        copied = bridge.rustMalloc(bytes, field.align);
        allocations.push({ ptr: copied, size: bytes, align: field.align });
        bridge.rustHeap().set(heap.subarray(pointer, pointer + bytes), copied);
        copyBorrowedTree(bridge, name, field.borrows, pointer, copied, length, field.size, heap, allocations);
      }
      writeU32(bridge.rustMemoryView(), target + field.pointerOffset, copied);
    }
  }
}
