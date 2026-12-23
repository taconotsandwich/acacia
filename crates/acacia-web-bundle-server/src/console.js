(parameter => {
    const page = new URLSearchParams(location.search).get(parameter) ?? '';
    const address = `/__acacia/console/${encodeURIComponent(page)}`;
    const pending = [];
    const text = value => {
        try { return value instanceof Error ? value.stack ?? String(value) : String(value); }
        catch { return '[unprintable]'; }
    };
    const send = async () => {
        if (pending.length === 0) return;
        const body = JSON.stringify(pending.splice(0));
        await fetch(address, {method:'POST', body}).catch(() => {});
    };
    let sending = Promise.resolve();
    globalThis.__acaciaFlushConsole = () => (sending = sending.then(send));
    for (const [method, level] of [['debug', 'info'], ['info', 'info'], ['log', 'info'], ['warn', 'warning'], ['error', 'error']]) {
        const write = console[method];
        console[method] = (...args) => {
            write.apply(console, args);
            pending.push({level, message:args.map(text).join(' ')});
            globalThis.__acaciaFlushConsole();
        };
    }
})
