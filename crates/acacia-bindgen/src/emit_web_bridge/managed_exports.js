async function resolveManagedExports(exportsRoot, module) {
  const bind = findExport(exportsRoot, "BrowserGetEntryPoints");
  const encoded = await bind();
  if (typeof encoded !== "string" || encoded.length > 256) {
    throw new Error("Invalid Acacia managed browser entry points");
  }
  const fields = encoded.split(",");
  const addresses = fields.map(Number);
  const entries = [
    ["BrowserInitializeForAcaciaHost", "_acacia_web_managed_call_0"],
    ["BrowserDispatchPacket", "_acacia_web_managed_call_2"],
    ["BrowserPlayEnter", "_acacia_web_managed_call_4"],
    ["BrowserPlayBeginGeneration", "_acacia_web_managed_call_0"],
    ["BrowserPlayBeginExit", "_acacia_web_managed_call_0"],
    ["BrowserPlayExit", "_acacia_web_managed_call_0"],
    ["BrowserPlayFree", "_acacia_web_managed_free"],
    ["BrowserDataLoad", "_acacia_web_managed_data_load"],
    ["BrowserDataEvict", "_acacia_web_managed_call_2"],
    ["BrowserDataReload", "_acacia_web_managed_call_4"],
    ["BrowserDispatchTests", "_acacia_web_managed_call_4"],
  ];
  if (!fields[0].trim() || addresses.length !== entries.length + 1 || addresses.some((value, index) =>
      !Number.isInteger(value) || value < 0 || value > 0xffffffff ||
      (value === 0 && index !== 0 && index !== entries.length))) {
    throw new Error("Invalid Acacia managed browser entry points");
  }
  if (addresses[0] !== ACACIA_MANAGED_ABI_VERSION) {
    throw new Error(`Acacia managed browser ABI mismatch: expected ${ACACIA_MANAGED_ABI_VERSION}, got ${addresses[0]}`);
  }
  const resolved = {};
  for (let index = 0; index < entries.length; index++) {
    const address = addresses[index + 1];
    if (address === 0) continue;
    const [name, helper] = entries[index];
    const invoke = module[helper];
    if (typeof invoke !== "function") {
      throw new Error(`Acacia managed browser native entry is missing: ${helper}`);
    }
    // These are indices in the managed function table. Only its own native
    // helpers may invoke them; never pass them to the Rust Wasm instance.
    resolved[name] = (...args) => invoke(address, ...args);
  }
  return resolved;
}

function dispatchManagedTests(bridge, request) {
  const bytes = new TextEncoder().encode(request);
  if (bytes.length === 0 || bytes.length > 0x7fffffff) {
    throw new Error("Invalid managed test request length");
  }
  const requestPtr = bridge.managedMalloc(bytes.length);
  if (requestPtr === 0) throw new Error("Could not allocate managed test request");
  let responsePtr = 0;
  try {
    bridge.managedHeap().set(bytes, requestPtr);
    const dispatch = bridge.exports.BrowserDispatchTests;
    const length = dispatch(requestPtr, bytes.length, 0, 0);
    if (!Number.isInteger(length) || length < 0 || length > 0x7fffffff) {
      throw new Error(`Managed test dispatcher failed: ${length}`);
    }
    responsePtr = bridge.managedMalloc(length);
    if (length > 0 && responsePtr === 0) throw new Error("Could not allocate managed test response");
    // The second call copies the cached response without executing the request again.
    const copied = dispatch(0, 0, responsePtr, length);
    if (copied !== length) throw new Error(`Managed test response changed: ${copied}`);
    // Browser text codecs reject views backed by a SharedArrayBuffer.
    return new TextDecoder().decode(bridge.managedHeap().slice(responsePtr, responsePtr + length));
  } finally {
    bridge.managedFree(responsePtr);
    bridge.managedFree(requestPtr);
  }
}
