#include <errno.h>
#include <stdint.h>
#include <emscripten.h>

#ifdef __EMSCRIPTEN_PTHREADS__
#include <emscripten/eventloop.h>
#include <emscripten/threading.h>
#include <pthread.h>

EMSCRIPTEN_KEEPALIVE void acacia_web_audio_finish(void)
{
    pthread_exit(NULL);
}

EM_JS(void, acacia_web_audio_receive, (uint32_t generation), {
    const finish = () => {
        try {
            _acacia_web_audio_finish();
        } catch (error) {
            if (error !== 'unwind') throw error;
        }
    };
    const receive = async event => {
        const data = event.data;
        if (!data || data.generation !== generation) return;
        if (data.acaciaAudio === 'setup') {
            globalThis.postMessage({ acaciaAudio: 'ready', generation });
            return;
        }
        if (data.acaciaAudio === 'cancel') {
            globalThis.removeEventListener('message', receive);
            finish();
            return;
        }
        if (data.acaciaAudio !== 'start') return;
        globalThis.removeEventListener('message', receive);
        try {
            const runner = await import(data.runner);
            await runner.run_audio_thread(data, Module);
        } catch (error) {
            globalThis.postMessage({
                acaciaAudio: 'failure', generation,
                message: error instanceof Error ? error.message : String(error),
            });
        } finally {
            finish();
        }
    };
    globalThis.addEventListener('message', receive);
    globalThis.postMessage({ acaciaAudio: 'ready', generation });
});

EM_JS(void, acacia_web_audio_attach, (uintptr_t thread, uint32_t generation), {
    globalThis.__acaciaAudioAttach(PThread.pthreads[thread], thread, generation);
});

static void *acacia_web_audio_entry(void *argument)
{
    acacia_web_audio_receive((uint32_t)(uintptr_t)argument);
    emscripten_unwind_to_js_event_loop();
    return NULL;
}
#endif

EMSCRIPTEN_KEEPALIVE int acacia_web_audio_start(uint32_t generation)
{
#ifdef __EMSCRIPTEN_PTHREADS__
    if (!emscripten_is_main_runtime_thread() || generation == 0) return EINVAL;
    pthread_attr_t attributes;
    int result = pthread_attr_init(&attributes);
    if (result != 0) return result;
    result = pthread_attr_setdetachstate(&attributes, PTHREAD_CREATE_DETACHED);
    pthread_t thread;
    if (result == 0) {
        result = pthread_create(&thread, &attributes, acacia_web_audio_entry,
                                (void *)(uintptr_t)generation);
    }
    pthread_attr_destroy(&attributes);
    if (result == 0) acacia_web_audio_attach((uintptr_t)thread, generation);
    return result;
#else
    (void)generation;
    return ENOTSUP;
#endif
}
