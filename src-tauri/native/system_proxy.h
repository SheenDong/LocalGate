#ifndef LOCALGATE_SYSTEM_PROXY_H
#define LOCALGATE_SYSTEM_PROXY_H

#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

typedef struct {
    int32_t kind;
    uint16_t port;
    char host[1024];
} LgProxyRoute;

void *lg_system_proxy_snapshot_create(void);
void lg_system_proxy_snapshot_release(void *snapshot);
ssize_t lg_system_proxy_routes(void *snapshot, const char *url, LgProxyRoute *routes, size_t capacity);
uint64_t lg_system_proxy_configuration_token(void);

typedef void (*LgProxyChangeCallback)(void *context);
void *lg_system_proxy_monitor_start(LgProxyChangeCallback callback, void *context);
void lg_system_proxy_monitor_stop(void *monitor);

#endif
