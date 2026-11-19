#define _GNU_SOURCE
#include <jack/types.h>
#include <link.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static void *(*real_open)(const char *, unsigned int, unsigned int *, ...);
static int (*real_close)(void *);
static int (*real_activate)(void *);
static atomic_uintptr_t active_client;
static atomic_bool injected;

static void *reject_second_stream(const char *name, unsigned int options, unsigned int *status) {
    if (atomic_load(&active_client) && !atomic_exchange(&injected, 1)) {
        *status = JackFailure | JackServerError;
        return NULL;
    }
    return real_open(name, options, status);
}

static int close_client(void *client) {
    int result = real_close(client);
    uintptr_t expected = (uintptr_t)client;
    atomic_compare_exchange_strong(&active_client, &expected, 0);
    return result;
}

static int activate_client(void *client) {
    int result = real_activate(client);
    if (result == 0) {
        uintptr_t expected = 0;
        atomic_compare_exchange_strong(&active_client, &expected, (uintptr_t)client);
    }
    return result;
}

unsigned int la_version(unsigned int version) {
    return version < LAV_CURRENT ? version : LAV_CURRENT;
}

unsigned int la_objopen(struct link_map *map, Lmid_t namespace, uintptr_t *cookie) {
    (void)map;
    (void)namespace;
    (void)cookie;
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}

uintptr_t la_symbind64(Elf64_Sym *symbol, unsigned int index, uintptr_t *reference,
                     uintptr_t *definition, unsigned int *flags, const char *name) {
    (void)index;
    (void)reference;
    (void)definition;
    (void)flags;
    if (strcmp(name, "jack_client_open") == 0) {
        real_open = (void *(*)(const char *, unsigned int, unsigned int *, ...))symbol->st_value;
        return (uintptr_t)reject_second_stream;
    }
    if (strcmp(name, "jack_client_close") == 0) {
        real_close = (int (*)(void *))symbol->st_value;
        return (uintptr_t)close_client;
    }
    if (strcmp(name, "jack_activate") == 0) {
        real_activate = (int (*)(void *))symbol->st_value;
        return (uintptr_t)activate_client;
    }
    return symbol->st_value;
}
