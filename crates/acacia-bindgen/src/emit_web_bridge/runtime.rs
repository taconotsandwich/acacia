pub(super) const WEB_BRIDGE_JS_RUNTIME: &str = r#"const ACACIA_MANAGED_ABI_VERSION = __ACACIA_MANAGED_ABI_VERSION__;

export function installAcaciaWebBridge(rust) {
  const bridge = new AcaciaWebBridge(rust);
  globalThis.__acaciaWebBridge = bridge;
  return bridge;
}

export async function installAcaciaManagedBridge(dotnetApi, exportsRoot, rust) {
  const module = dotnetApi.Module ?? dotnetApi.module;
  if (!module || !module.HEAPU8 || typeof module._malloc !== "function" || typeof module._free !== "function") {
    throw new Error("Acacia managed bridge could not locate the .NET wasm heap and allocator");
  }
  const exports = await resolveManagedExports(exportsRoot, module);
  if (functionSpecs.acacia_audio_processor_register_effect?.audioProcessor) {
    installAcaciaAudioProcessorHost(rust.memory, module);
  }
  if (
    functionSpecs.acacia_script_fixed_arena_slot_lookup
    && rust?.memory instanceof WebAssembly.Memory
    && module.wasmMemory instanceof WebAssembly.Memory
    && rust.memory !== module.wasmMemory
  ) {
    installAcaciaFixedArenaHost(rust, module);
  }
  const bridge = new AcaciaManagedBridge(module, exports, rust);
  bridge.install();
  return bridge;
}

class AcaciaWebBridge {
  constructor(rust) {
    this.rust = rust;
  }

  invoke(name, getDotHeap, dotMalloc, dotFree, args) {
    const spec = functionSpecs[name];
    if (!spec) {
      throw new Error(`Acacia web bridge has no ABI descriptor for ${name}`);
    }
    if (spec.audioProcessor) return registerAudioProcessor(this, spec.audioProcessor, getDotHeap, args);
    if (spec.unsupportedCallback) {
      throw new Error(`Acacia web bridge cannot transfer callbacks between Wasm instances: ${name}`);
    }
    if (spec.releaseBuffer) {
      dotFree(Number(args[0]));
      return toCResult(spec.result, 0);
    }
    const dotHeap = getDotHeap();
    const rustFn = this.rust[name];
    if (typeof rustFn !== "function") {
      throw new Error(`Acacia web bridge missing Rust export: ${name}`);
    }
    const prepared = [];
    const rustArgs = [];
    try {
      for (let i = 0; i < spec.params.length; i++) {
        const param = spec.params[i];
        const arg = args[i];
        if (param.kind === "scalar") {
          rustArgs.push(toRustScalar(param.type, arg));
          prepared.push({ kind: "none" });
        } else if (param.kind === "valuePtr") {
          const ptr = Number(arg);
          if (ptr === 0) {
            rustArgs.push(0);
            prepared.push({ kind: "none" });
          } else {
            const rustPtr = this.rustMalloc(param.size, param.align);
            this.rustHeap().set(dotHeap.subarray(ptr, ptr + param.size), rustPtr);
            rustArgs.push(rustPtr);
            prepared.push({ kind: "rust", ptr: rustPtr, size: param.size, align: param.align });
          }
        } else if (param.kind === "ptr") {
          const item = this.preparePointer(name, param, arg, args, prepared, dotHeap, dotMalloc);
          rustArgs.push(item.rustArg);
          prepared.push(item);
        } else if (param.kind === "fnPointer") {
          throw new Error(`Acacia web bridge cannot pass function pointer parameter ${i} of ${name}: managed code and Rust have separate function tables in the browser`);
        } else {
          throw new Error(`Acacia web bridge unsupported parameter kind '${param.kind}' for ${name}`);
        }
      }
      const result = rustFn(...rustArgs);
      this.copyPointerOutputs(name, spec, args, prepared, getDotHeap, dotMalloc);
      return toCResult(spec.result, result);
    } finally {
      for (const item of prepared.reverse()) {
        this.releasePrepared(item);
      }
    }
  }

  preparePointer(name, param, arg, args, prepared, dotHeap, dotMalloc) {
    if (param.unsupported) {
      throw new Error(`Acacia web bridge does not support browser call ${name} for this pointer layout`);
    }
    const dotPtr = Number(arg);
    if (param.cStringArray) {
      return this.prepareCStringArray(name, param, dotPtr, args, dotHeap);
    }
    if (param.stringOut || param.bufferRelease) {
      const rustPtr = this.rustMalloc(4, 4);
      writeU32(this.rustMemoryView(), rustPtr, 0);
      return {
        kind: "stringOut",
        rustArg: rustPtr,
        ptr: rustPtr,
        size: 4,
        align: 4,
        dotPtr,
        lengthParam: param.lengthParam,
        bufferRelease: param.bufferRelease ?? "acacia_ui_free_string",
      };
    }
    const byteLength = pointerByteLength(param, args);
    if (dotPtr === 0 || byteLength === 0) {
      return { kind: "none", rustArg: 0 };
    }
    if (!Number.isSafeInteger(dotPtr) || dotPtr < 0 || !Number.isSafeInteger(byteLength)
        || byteLength < 0 || dotPtr > dotHeap.length || byteLength > dotHeap.length - dotPtr) {
      throw new Error(`Invalid pointer memory in ${name}`);
    }
    const rustPtr = this.rustMalloc(byteLength, param.align);
    this.rustHeap().set(dotHeap.subarray(dotPtr, dotPtr + byteLength), rustPtr);
    if (param.borrows) {
      const item = { kind: "many", rustArg: rustPtr, allocations: [{ ptr: rustPtr, size: byteLength, align: param.align }] };
      try {
        copyBorrowedTree(this, name, param.borrows, dotPtr, rustPtr, byteLength / param.size, param.size, dotHeap, item.allocations);
        return item;
      } catch (error) {
        this.releasePrepared(item);
        throw error;
      }
    }
    return {
      kind: "ptr",
      rustArg: rustPtr,
      ptr: rustPtr,
      size: byteLength,
      align: param.align,
      dotPtr,
      mutable: param.mutable,
    };
  }

  prepareCStringArray(name, param, dotPtr, args, dotHeap) {
    if (param.lengthParam === null) {
      throw new Error(`Acacia web bridge has no length for the C string array passed to ${name}`);
    }
    const count = Number(args[param.lengthParam]);
    if (dotPtr === 0 || count === 0) {
      return { kind: "none", rustArg: 0 };
    }
    const dotView = new DataView(dotHeap.buffer);
    const rustArrayPtr = this.rustMalloc(count * 4, 4);
    const rustView = this.rustMemoryView();
    const allocations = [{ ptr: rustArrayPtr, size: count * 4, align: 4 }];
    for (let i = 0; i < count; i++) {
      const stringPtr = dotView.getUint32(dotPtr + i * 4, true);
      if (stringPtr === 0) {
        writeU32(rustView, rustArrayPtr + i * 4, 0);
        continue;
      }
      let len = 0;
      while (dotHeap[stringPtr + len] !== 0) {
        len++;
      }
      const rustStringPtr = this.rustMalloc(len + 1, 1);
      this.rustHeap().set(dotHeap.subarray(stringPtr, stringPtr + len + 1), rustStringPtr);
      writeU32(rustView, rustArrayPtr + i * 4, rustStringPtr);
      allocations.push({ ptr: rustStringPtr, size: len + 1, align: 1 });
    }
    return { kind: "many", rustArg: rustArrayPtr, allocations };
  }

  copyPointerOutputs(name, spec, args, prepared, getDotHeap, dotMalloc) {
    const stringLengthParams = new Set();
    for (const item of prepared) {
      if (item.kind === "stringOut" && item.lengthParam !== null) {
        stringLengthParams.add(item.lengthParam);
      }
    }
    const rustHeap = this.rustHeap();
    for (let i = 0; i < prepared.length; i++) {
      const item = prepared[i];
      const param = spec.params[i];
      if (stringLengthParams.has(i)) {
        continue;
      }
      if (item.kind === "ptr" && item.mutable) {
        getDotHeap().set(rustHeap.subarray(item.ptr, item.ptr + item.size), item.dotPtr);
      } else if (item.kind === "stringOut") {
        this.copyStringOutput(name, item, prepared, getDotHeap, dotMalloc);
      }
    }
  }

  copyStringOutput(name, item, prepared, getDotHeap, dotMalloc) {
    if (item.dotPtr === 0) {
      throw new Error(`Acacia web bridge received null string output pointer for ${name}`);
    }
    const rustView = this.rustMemoryView();
    const rustStringPtr = readU32(rustView, item.ptr);
    const lenItem = item.lengthParam === null ? null : prepared[item.lengthParam];
    const rustLen = lenItem && lenItem.kind === "ptr" ? readI32(rustView, lenItem.ptr) : 0;
    const writeOutput = (ptr, len) => {
      const dotView = new DataView(getDotHeap().buffer);
      dotView.setUint32(item.dotPtr, ptr, true);
      if (lenItem && lenItem.kind === "ptr") {
        dotView.setInt32(lenItem.dotPtr, len, true);
      }
    };
    if (rustStringPtr === 0 || rustLen <= 0) {
      writeOutput(0, 0);
      return;
    }
    const release = this.rust[item.bufferRelease];
    if (typeof release !== "function") {
      throw new Error(`Acacia web bridge missing buffer release export: ${item.bufferRelease}`);
    }
    try {
      const dotStringPtr = dotMalloc(rustLen);
      if (dotStringPtr === 0) {
        throw new Error(`Acacia web bridge could not allocate output buffer for ${name}`);
      }
      getDotHeap().set(this.rustHeap().subarray(rustStringPtr, rustStringPtr + rustLen), dotStringPtr);
      writeOutput(dotStringPtr, rustLen);
    } finally {
      release(rustStringPtr, rustLen);
    }
  }

  releasePrepared(item) {
    if (item.kind === "rust" || item.kind === "ptr" || item.kind === "stringOut") {
      this.rustFree(item.ptr, item.size, item.align);
    } else if (item.kind === "many") {
      for (const allocation of item.allocations.reverse()) {
        this.rustFree(allocation.ptr, allocation.size, allocation.align);
      }
    }
  }

  rustMalloc(size, align) {
    return acaciaRustMalloc(this.rust, size, align);
  }

  rustFree(ptr, size, align) {
    acaciaRustFree(this.rust, ptr, size, align);
  }

  rustHeap() {
    return new Uint8Array(this.rust.memory.buffer);
  }

  rustMemoryView() {
    return new DataView(this.rust.memory.buffer);
  }
}

class AcaciaManagedBridge {
  constructor(module, exports, rust) {
    this.exports = exports;
    this.rust = rust;
    this.responseAllocations = new Map();
    this.module = module;
    this.testDispatcher = exports.BrowserDispatchTests
      ? request => dispatchManagedTests(this, request) : undefined;
  }

  install() {
    globalThis.__acaciaManagedHasScripts = () => true;
    globalThis.__acaciaManagedInit = () => this.exports.BrowserInitializeForAcaciaHost();
    globalThis.__acaciaManagedDispatchPacket = (packetPtr, packetLen) =>
      this.dispatchPacket(packetPtr, packetLen);
    globalThis.__acaciaManagedDataLoad = (assetPtr, assetLen, typeId, payloadPtr, payloadLen) =>
      this.dataLoad(assetPtr, assetLen, typeId, payloadPtr, payloadLen);
    globalThis.__acaciaManagedDataEvict = (assetPtr, assetLen) => this.dataEvict(assetPtr, assetLen);
    globalThis.__acaciaManagedDataReload = (assetPtr, assetLen, payloadPtr, payloadLen) =>
      this.dataReload(assetPtr, assetLen, payloadPtr, payloadLen);
    globalThis.__acaciaManagedPlayEnter = (bufPtr, bufLen, outPtrPtr, outLenPtr) =>
      this.playEnter(bufPtr, bufLen, outPtrPtr, outLenPtr);
    globalThis.__acaciaManagedPlayBeginGeneration = () => Number(this.exports.BrowserPlayBeginGeneration());
    globalThis.__acaciaManagedPlayBeginExit = () => Number(this.exports.BrowserPlayBeginExit());
    globalThis.__acaciaManagedPlayExit = () => Number(this.exports.BrowserPlayExit());
    globalThis.__acaciaManagedPlayFree = ptr => this.playFree(ptr);
  }

  dispatchPacket(packetPtr, packetLen) {
    const rustPtr = Number(packetPtr);
    const capacity = Number(packetLen);
    const rustView = this.rustView();
    const identity = {
      opcode: rustView.getUint16(rustPtr + 8, true),
      requestId: rustView.getBigUint64(rustPtr + 40, true),
      storageEpoch: rustView.getBigUint64(rustPtr + 56, true),
    };
    const managedPtr = this.copyRustToManaged(rustPtr, capacity);
    let status = 12;
    try {
      status = Number(this.exports.BrowserDispatchPacket(managedPtr, capacity));
    } catch (error) {
      reportManagedBridgeError("BrowserDispatchPacket", error);
      const message = error instanceof Error ? error.message : String(error);
      this.writeDispatchFatal(managedPtr, capacity, identity, message);
      status = 12;
    } finally {
      try {
        this.copyManagedToRust(managedPtr, rustPtr, capacity);
      } finally {
        this.managedFree(managedPtr);
      }
    }
    return status;
  }

  writeDispatchFatal(managedPtr, capacity, identity, message) {
    const packet = this.managedHeap().subarray(managedPtr, managedPtr + capacity);
    packet.fill(0);
    const detail = packet.subarray(64, Math.min(capacity, 64 + 4096));
    const encodedDetail = new Uint8Array(detail.length);
    const encoded = new TextEncoder().encodeInto(
      `Managed browser dispatch failed: ${message}`,
      encodedDetail);
    const detailLength = encoded.written;
    detail.set(encodedDetail.subarray(0, detailLength));
    const view = new DataView(packet.buffer, packet.byteOffset, packet.byteLength);
    view.setUint32(0, 0x50534341, true);
    view.setUint16(4, 1, true);
    view.setUint16(6, 64, true);
    view.setUint16(8, identity.opcode, true);
    view.setUint16(10, 0x0009, true);
    view.setUint32(12, 12, true);
    view.setUint32(16, 64 + detailLength, true);
    view.setUint32(20, 64 + detailLength, true);
    view.setUint32(32, detailLength === 0 ? 0 : 64, true);
    view.setUint32(36, detailLength, true);
    view.setBigUint64(40, identity.requestId, true);
    view.setBigUint64(56, identity.storageEpoch, true);
  }

  dataLoad(assetPtr, assetLen, typeId, payloadPtr, payloadLen) {
    const managedAssetPtr = this.copyRustToManaged(assetPtr, assetLen);
    const managedPayloadPtr = this.copyRustToManaged(payloadPtr, payloadLen);
    try {
      return this.exports.BrowserDataLoad(managedAssetPtr, Number(assetLen), toManagedI64Bits(typeId), managedPayloadPtr, Number(payloadLen));
    } finally {
      this.managedFree(managedPayloadPtr);
      this.managedFree(managedAssetPtr);
    }
  }

  dataEvict(assetPtr, assetLen) {
    const managedAssetPtr = this.copyRustToManaged(assetPtr, assetLen);
    try {
      return this.exports.BrowserDataEvict(managedAssetPtr, Number(assetLen));
    } finally {
      this.managedFree(managedAssetPtr);
    }
  }

  dataReload(assetPtr, assetLen, payloadPtr, payloadLen) {
    const managedAssetPtr = this.copyRustToManaged(assetPtr, assetLen);
    const managedPayloadPtr = this.copyRustToManaged(payloadPtr, payloadLen);
    try {
      return this.exports.BrowserDataReload(managedAssetPtr, Number(assetLen), managedPayloadPtr, Number(payloadLen));
    } finally {
      this.managedFree(managedPayloadPtr);
      this.managedFree(managedAssetPtr);
    }
  }

  playEnter(bufPtr, bufLen, outPtrPtr, outLenPtr) {
    const managedBufPtr = this.copyRustToManaged(bufPtr, bufLen);
    const managedOutPtrCell = this.managedMalloc(4);
    const managedOutLenCell = this.managedMalloc(4);
    const managedView = this.managedView();
    managedView.setUint32(managedOutPtrCell, 0, true);
    managedView.setInt32(managedOutLenCell, 0, true);
    try {
      const created = this.exports.BrowserPlayEnter(managedBufPtr, bufLen, managedOutPtrCell, managedOutLenCell);
      const managedResponseView = this.managedView();
      const managedResponsePtr = managedResponseView.getUint32(managedOutPtrCell, true);
      const responseLen = managedResponseView.getInt32(managedOutLenCell, true);
      if (managedResponsePtr === 0 || responseLen <= 0) {
        const rustView = this.rustView();
        rustView.setUint32(Number(outPtrPtr), 0, true);
        rustView.setInt32(Number(outLenPtr), 0, true);
        if (managedResponsePtr !== 0) {
          this.exports.BrowserPlayFree(managedResponsePtr);
        }
        return created;
      }
      let rustResponsePtr = 0;
      try {
        rustResponsePtr = acaciaRustMalloc(this.rust, responseLen, 1);
        this.rustHeap().set(this.managedHeap().subarray(managedResponsePtr, managedResponsePtr + responseLen), rustResponsePtr);
        const rustView = this.rustView();
        rustView.setUint32(Number(outPtrPtr), rustResponsePtr, true);
        rustView.setInt32(Number(outLenPtr), responseLen, true);
        this.responseAllocations.set(rustResponsePtr, { managedResponsePtr, responseLen });
        return created;
      } catch (error) {
        try {
          this.exports.BrowserPlayFree(managedResponsePtr);
        } catch (cleanupError) {
          reportManagedBridgeError("BrowserPlayFree after PlayEnter failure", cleanupError);
        }
        try {
          acaciaRustFree(this.rust, rustResponsePtr, responseLen, 1);
        } catch (cleanupError) {
          reportManagedBridgeError("Rust response free after PlayEnter failure", cleanupError);
        }
        throw error;
      }
    } finally {
      this.managedFree(managedOutLenCell);
      this.managedFree(managedOutPtrCell);
      this.managedFree(managedBufPtr);
    }
  }

  playFree(ptr) {
    const rustPtr = Number(ptr);
    const allocation = this.responseAllocations.get(rustPtr);
    if (allocation !== undefined) {
      this.responseAllocations.delete(rustPtr);
      try {
        this.managedHeap().set(
          this.rustHeap().subarray(rustPtr, rustPtr + allocation.responseLen),
          allocation.managedResponsePtr);
      } finally {
        try {
          this.exports.BrowserPlayFree(allocation.managedResponsePtr);
        } finally {
          acaciaRustFree(this.rust, rustPtr, allocation.responseLen, 1);
        }
      }
    }
  }

  copyRustToManaged(ptr, len) {
    const size = Number(len);
    if (Number(ptr) === 0 || size <= 0) {
      return 0;
    }
    const managedPtr = this.managedMalloc(size);
    this.managedHeap().set(this.rustHeap().subarray(Number(ptr), Number(ptr) + size), managedPtr);
    return managedPtr;
  }

  copyManagedToRust(managedPtr, rustPtr, len) {
    const size = Number(len);
    this.rustHeap().set(
      this.managedHeap().subarray(Number(managedPtr), Number(managedPtr) + size),
      Number(rustPtr));
  }

  managedMalloc(size) {
    if (Number(size) <= 0) {
      return 0;
    }
    return this.module._malloc(Number(size));
  }

  managedFree(ptr) {
    if (Number(ptr) !== 0) {
      this.module._free(Number(ptr));
    }
  }

  managedHeap() {
    return new Uint8Array(this.module.HEAPU8.buffer);
  }

  managedView() {
    return new DataView(this.module.HEAPU8.buffer);
  }

  rustHeap() {
    return new Uint8Array(this.rust.memory.buffer);
  }

  rustView() {
    return new DataView(this.rust.memory.buffer);
  }
}

function acaciaRustMalloc(rust, size, align) {
  const byteLength = Number(size);
  if (byteLength <= 0) {
    return 0;
  }
  const allocator = rust.acacia_web_bridge_alloc;
  if (typeof allocator !== "function") {
    throw new Error("Acacia web bridge missing Rust export: acacia_web_bridge_alloc");
  }
  const ptr = Number(allocator(byteLength, Number(align)));
  if (ptr === 0) {
    throw new Error(`Acacia web bridge allocation failed for ${byteLength} bytes`);
  }
  return ptr;
}

function reportManagedBridgeError(name, error) {
  const message = error instanceof Error ? error.stack ?? error.message : String(error);
  const text = `Acacia managed browser callback ${name} failed: ${message}`;
  globalThis.__acaciaManagedBridgeLastError = text;
  console.error(text);
  if (typeof globalThis.__acaciaShowError === "function") {
    globalThis.__acaciaShowError(text);
  }
}

function acaciaRustFree(rust, ptr, size, align) {
  const address = Number(ptr);
  const byteLength = Number(size);
  if (address === 0 || byteLength <= 0) {
    return;
  }
  const free = rust.acacia_web_bridge_free;
  if (typeof free !== "function") {
    throw new Error("Acacia web bridge missing Rust export: acacia_web_bridge_free");
  }
  free(address, byteLength, Number(align));
}

function pointerByteLength(param, args) {
  if (param.fixedBytes !== undefined) {
    return param.fixedBytes;
  }
  if (param.lengthParam !== null) {
    const count = Number(args[param.lengthParam]);
    const multiplier = param.lengthMultiplier === undefined
      ? (param.elementsPerCount ?? 1)
      : Number(args[param.lengthMultiplier]);
    const elements = count * multiplier;
    const bytes = elements * param.size;
    if (!Number.isSafeInteger(count) || count < 0
        || !Number.isSafeInteger(multiplier) || multiplier < 0
        || !Number.isSafeInteger(elements) || elements < 0
        || !Number.isSafeInteger(bytes) || bytes < 0) {
      throw new Error("Invalid web bridge buffer length");
    }
    return bytes;
  }
  return param.size;
}

function toRustScalar(type, value) {
  if (type === "u64" || type === "i64") {
    return typeof value === "bigint" ? value : BigInt(value);
  }
  return Number(value);
}

function toCResult(type, value) {
  if (type === "void") {
    return undefined;
  }
  if (type === "u64" || type === "i64") {
    return typeof value === "bigint" ? value : BigInt(value);
  }
  return Number(value);
}

function toManagedI64Bits(value) {
  const bigint = typeof value === "bigint" ? value : BigInt(value);
  return BigInt.asIntN(64, bigint);
}

function readU32(view, ptr) {
  return view.getUint32(Number(ptr), true);
}

function readI32(view, ptr) {
  return view.getInt32(Number(ptr), true);
}

function writeU32(view, ptr, value) {
  view.setUint32(Number(ptr), Number(value), true);
}

function findExport(root, name) {
  const match = findExports(root, name);
  if (match.length !== 1) {
    throw new Error(`Expected exactly one managed export named ${name}, found ${match.length}`);
  }
  return match[0];
}

function findExports(root, name) {
  const matches = [];
  const seen = new Set();
  const visit = value => {
    if (!value || typeof value !== "object" || seen.has(value)) {
      return;
    }
    seen.add(value);
    for (const key of Reflect.ownKeys(value)) {
      const child = value[key];
      if (key === name && typeof child === "function") {
        matches.push(child);
      } else if (child && typeof child === "object") {
        visit(child);
      }
    }
  };
  visit(root);
  return matches;
}
"#;
