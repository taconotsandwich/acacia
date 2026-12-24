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
    const post = (level, message) => {
        pending.push({level, message});
        globalThis.__acaciaFlushConsole();
    };
    globalThis.__acaciaFlushConsole = () => (sending = sending.then(send));
    for (const [method, level] of [['debug', 'info'], ['info', 'info'], ['log', 'info'], ['warn', 'warning'], ['error', 'error']]) {
        const write = console[method];
        console[method] = (...args) => {
            write.apply(console, args);
            post(level, args.map(text).join(' '));
        };
    }
    let shown;
    new MutationObserver(() => {
        const failure = document.getElementById('acacia-error')?.textContent.trim();
        if (!failure || failure === shown) return;
        shown = failure;
        post('failure', failure);
    }).observe(document, {childList:true, subtree:true});
})
