const FIXED_ARENA_PAGE_BYTES = 131_072;
const FIXED_ARENA_MAX_PAGES = 4_096;
const FIXED_ARENA_WORD_BYTES = 8;
const FIXED_ARENA_PAGE_WORDS = FIXED_ARENA_PAGE_BYTES / FIXED_ARENA_WORD_BYTES;
const FIXED_ARENA_SLOT_HEADER_BYTES = 8;

/**
 * @typedef {{wasmMemory: WebAssembly.Memory} & Record<string, unknown>} FixedArenaManagedModule
 * @param {{memory: WebAssembly.Memory, acacia_script_fixed_arena_page_address?: Function}} rust
 * @param {FixedArenaManagedModule} module
 */
export function installAcaciaFixedArenaHost(rust, module) {
    if (!rust || typeof rust.acacia_script_fixed_arena_page_address !== "function") {
        throw new Error("Rust fixed-field arena page lookup export is missing");
    }
    const memory = createAcaciaAudioMemoryBridge(rust.memory, module.wasmMemory);
    /** @type {Map<number, number>} */
    const pageBases = new Map();

    const resolvePageBase = page => {
        const normalizedPage = page >>> 0;
        if (normalizedPage >= FIXED_ARENA_MAX_PAGES) {
            return null;
        }
        const cached = pageBases.get(normalizedPage);
        if (cached !== undefined) {
            return cached;
        }
        const scratch = acaciaRustMalloc(rust, 8, 8);
        try {
            const status = rust.acacia_script_fixed_arena_page_address(normalizedPage, scratch);
            if (status !== 0) {
                return null;
            }
            const address = BigInt.asUintN(64, memory.rustLoad64(scratch));
            if (address <= 0n || address > 0xffff_ffffn) {
                return null;
            }
            const base = Number(address);
            pageBases.set(normalizedPage, base);
            return base;
        } finally {
            acaciaRustFree(rust, scratch, 8, 8);
        }
    };

    const checkSlot = (page, wordOffset, expectedGeneration, sliceOffset, sliceLen) => {
        const expectedGen = expectedGeneration >>> 0;
        if (expectedGen === 0) {
            return null;
        }
        const word = wordOffset >>> 0;
        if (word >= FIXED_ARENA_PAGE_WORDS) {
            return null;
        }
        const pageBase = resolvePageBase(page);
        if (pageBase === null) {
            return null;
        }
        const headerAddr = (pageBase + word * FIXED_ARENA_WORD_BYTES) >>> 0;
        const headerWord = BigInt.asUintN(64, memory.rustLoad64(headerAddr));
        const liveGen = Number(BigInt.asUintN(32, headerWord));
        const liveLen = Number(BigInt.asUintN(32, headerWord >> 32n));
        if (liveGen !== expectedGen) {
            return null;
        }
        const offset = sliceOffset >>> 0;
        const len = sliceLen >>> 0;
        if (offset > liveLen || len > liveLen - offset) {
            return null;
        }
        if (word * FIXED_ARENA_WORD_BYTES + FIXED_ARENA_SLOT_HEADER_BYTES + liveLen > FIXED_ARENA_PAGE_BYTES) {
            return null;
        }
        return {
            headerAddr,
            payloadAddr: (headerAddr + FIXED_ARENA_SLOT_HEADER_BYTES + offset) >>> 0,
            len,
        };
    };

    const host = {
        read(page, wordOffset, expectedGeneration, sliceOffset, destination, sliceLen) {
            const slot = checkSlot(page, wordOffset, expectedGeneration, sliceOffset, sliceLen);
            if (slot === null) {
                return 0;
            }
            if (slot.len > 0) {
                const dst = destination >>> 0;
                if (dst === 0) {
                    return 0;
                }
                memory.toManaged(dst, slot.payloadAddr, slot.len);
                const confirmWord = BigInt.asUintN(64, memory.rustLoad64(slot.headerAddr));
                const confirmGen = Number(BigInt.asUintN(32, confirmWord));
                if (confirmGen !== (expectedGeneration >>> 0)) {
                    return 0;
                }
            }
            return 1;
        },
        write(page, wordOffset, expectedGeneration, sliceOffset, source, sliceLen) {
            const slot = checkSlot(page, wordOffset, expectedGeneration, sliceOffset, sliceLen);
            if (slot === null) {
                return 0;
            }
            if (slot.len > 0) {
                const src = source >>> 0;
                if (src === 0) {
                    return 0;
                }
                memory.toRust(slot.payloadAddr, src, slot.len);
            }
            return 1;
        },
    };

    globalThis.__acaciaFixedArena = host;
    return () => {
        if (globalThis.__acaciaFixedArena === host) {
            delete globalThis.__acaciaFixedArena;
        }
    };
}
