#define _GNU_SOURCE
#include <link.h>
#include <stdatomic.h>
#include <stdint.h>
#include <string.h>

static int (*real_activate)(void *);
static atomic_uint attempts;

static int reject_first_two(void *client) {
    if (atomic_fetch_add(&attempts, 1) < 2) {
        return -1;
    }
    return real_activate(client);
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
    if (strcmp(name, "jack_activate") == 0) {
        real_activate = (int (*)(void *))symbol->st_value;
        return (uintptr_t)reject_first_two;
    }
    return symbol->st_value;
}
