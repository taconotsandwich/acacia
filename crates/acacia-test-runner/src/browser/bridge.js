let failure;
let rejectPending;
function fail(message) {
    failure ??= String(message);
    rejectPending?.(new Error(failure));
}
globalThis.__acaciaTestPanic = fail;
globalThis.addEventListener('error', event => fail(event.error ?? event.message));
globalThis.addEventListener('unhandledrejection', event => fail(event.reason));

async function exchange(request) {
    while (typeof globalThis.__acaciaTestExchange !== 'function') {
        const error = document.querySelector('#acacia-error');
        if (error && error.textContent.trim()) throw new Error(error.textContent);
        await new Promise(resolve => setTimeout(resolve, 20));
    }
    return globalThis.__acaciaTestExchange(request);
}

for (;;) {
    const next = await fetch('/__acacia_test/next');
    if (next.status === 204) continue;
    const request = await next.text();
    const envelope = JSON.parse(request);
    let response;
    try {
        if (failure) throw new Error(failure);
        const failed = new Promise((_, reject) => { rejectPending = reject; });
        response = await Promise.race([failed, exchange(request)]);
    }
    catch (error) { response = JSON.stringify({id:envelope.id,response:{Invalid:String(error)}}); }
    finally { rejectPending = undefined; }
    await globalThis.__acaciaTestFlushConsole?.();
    await fetch('/__acacia_test/answer', {method:'POST', body:response});
    if (envelope.request === 'Shutdown') break;
}
