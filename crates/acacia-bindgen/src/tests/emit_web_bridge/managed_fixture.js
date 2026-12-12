function managedExportsFixture(module, callbacks) {
  const names = [
    "BrowserInitializeForAcaciaHost", "BrowserDispatchPacket", "BrowserPlayEnter",
    "BrowserPlayBeginGeneration", "BrowserPlayBeginExit", "BrowserPlayExit",
    "BrowserPlayFree", "BrowserDataLoad", "BrowserDataEvict", "BrowserDataReload",
    "BrowserDispatchTests",
  ];
  const table = new Map();
  const addresses = names.map((name, index) => {
    if (name === "BrowserDispatchTests" && !callbacks[name]) return 0;
    const address = 101 + index * 7;
    table.set(address, callbacks[name]);
    return address;
  });
  const invoke = (address, ...args) => {
    const callback = table.get(address);
    if (typeof callback !== "function") throw new Error(`Invalid managed function index ${address}`);
    return callback(...args);
  };
  module._acacia_web_managed_call_0 = invoke;
  module._acacia_web_managed_call_2 = invoke;
  module._acacia_web_managed_call_4 = invoke;
  module._acacia_web_managed_data_load = invoke;
  module._acacia_web_managed_free = invoke;
  return { BrowserGetEntryPoints: async () => [ACACIA_MANAGED_ABI_VERSION, ...addresses].join(",") };
}
