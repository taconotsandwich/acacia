#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <jack/jack.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

static atomic_bool stopping;
static atomic_bool shutdown_seen;

static int process(jack_nframes_t frames, void *data) {
    (void)frames;
    (void)data;
    return 0;
}

static void shutdown_notice(void *data) {
    (void)data;
    atomic_store(&shutdown_seen, true);
}

static void open_probe(void) {
    jack_status_t status = 0;
    jack_client_t *client = jack_client_open("acacia_native_probe", JackNoStartServer, &status);
    if (client) {
        jack_client_close(client);
    }
}

static void *discovery(void *data) {
    (void)data;
    const struct timespec delay = {.tv_nsec = 1000000};
    while (!atomic_load(&stopping)) {
        open_probe();
        nanosleep(&delay, NULL);
    }
    return NULL;
}

static void restart(void) {
    const char *path = getenv("ACACIA_AUDIO_TEST_CONTROL");
    assert(path);
    struct sockaddr_un address = {.sun_family = AF_UNIX};
    assert(strlen(path) < sizeof(address.sun_path));
    strcpy(address.sun_path, path);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    assert(fd >= 0);
    assert(connect(fd, (struct sockaddr *)&address, sizeof(address)) == 0);
    FILE *connection = fdopen(fd, "r+");
    assert(connection);
    assert(fprintf(connection, "{\"action\":\"restart\",\"downtime_ms\":500,\"pid\":%ld}\n", (long)getpid()) > 0);
    assert(fflush(connection) == 0);
    char reply[4096];
    assert(fgets(reply, sizeof(reply), connection));
    assert(strstr(reply, "\"ok\": true"));
    assert(fclose(connection) == 0);
}

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "reopen";
    assert(strcmp(mode, "idle") == 0 || strcmp(mode, "reopen") == 0 ||
           strcmp(mode, "discovery") == 0 || strcmp(mode, "reopen_close_only") == 0 ||
           strcmp(mode, "discovery_close_only") == 0);
    bool discover = strstr(mode, "discovery") != NULL;
    assert(atomic_is_lock_free(&shutdown_seen));
    jack_status_t status = 0;
    jack_client_t *client = jack_client_open("acacia_native_held", JackNoStartServer, &status);
    assert(client);
    jack_on_shutdown(client, shutdown_notice, NULL);
    assert(jack_set_process_callback(client, process, NULL) == 0);
    assert(jack_activate(client) == 0);
    fprintf(stderr, "held client=%p mode=%s libjack=%s\n", (void *)client, mode, jack_get_version_string());
    pthread_t thread;
    if (discover) {
        assert(pthread_create(&thread, NULL, discovery, NULL) == 0);
    }
    restart();
    if (discover) {
        atomic_store(&stopping, true);
        assert(pthread_join(thread, NULL) == 0);
    }
    if (strstr(mode, "reopen")) {
        open_probe();
    }
    assert(atomic_load(&shutdown_seen));
    if (!strstr(mode, "close_only")) {
        fprintf(stderr, "deactivating held client=%p\n", (void *)client);
        int result = jack_deactivate(client);
        fprintf(stderr, "deactivate returned %d\n", result);
    }
    fprintf(stderr, "closing held client=%p\n", (void *)client);
    int result = jack_client_close(client);
    fprintf(stderr, "close returned %d\n", result);
    return 0;
}
