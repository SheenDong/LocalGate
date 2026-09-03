#import <CFNetwork/CFNetwork.h>
#import <CoreFoundation/CoreFoundation.h>
#import <SystemConfiguration/SystemConfiguration.h>
#import <dispatch/dispatch.h>
#include "system_proxy.h"
#include <string.h>

@interface LgSystemProxyMonitor : NSObject {
@public
    SCDynamicStoreRef _store;
    dispatch_queue_t _queue;
    LgProxyChangeCallback _callback;
    void *_context;
}
- (instancetype)initWithCallback:(LgProxyChangeCallback)callback context:(void *)context;
- (void)stop;
@end

static void dynamic_store_changed(SCDynamicStoreRef store, CFArrayRef changed_keys, void *info) {
    (void)store;
    (void)changed_keys;
    LgSystemProxyMonitor *monitor = (__bridge LgSystemProxyMonitor *)info;
    if (monitor->_callback != NULL) monitor->_callback(monitor->_context);
}

static void dispatch_barrier_complete(void *context) { (void)context; }

@implementation LgSystemProxyMonitor
- (instancetype)initWithCallback:(LgProxyChangeCallback)callback context:(void *)context {
    self = [super init];
    if (self == nil) return nil;
    _callback = callback;
    _context = context;
    SCDynamicStoreContext store_context = { 0, (__bridge void *)self, NULL, NULL, NULL };
    _store = SCDynamicStoreCreate(kCFAllocatorDefault, CFSTR("dev.localgate.system-proxy"), dynamic_store_changed, &store_context);
    if (_store == NULL) return nil;
    const void *key_values[] = {
        CFSTR("State:/Network/Global/Proxies"),
        CFSTR("Setup:/Network/Global/Proxies"),
        CFSTR("State:/Network/Global/IPv4"),
        CFSTR("State:/Network/Global/IPv6")
    };
    const void *pattern_values[] = { CFSTR("State:/Network/Service/.*/Proxies"), CFSTR("Setup:/Network/Service/.*/Proxies") };
    CFArrayRef keys = CFArrayCreate(kCFAllocatorDefault, key_values, 4, &kCFTypeArrayCallBacks);
    CFArrayRef patterns = CFArrayCreate(kCFAllocatorDefault, pattern_values, 2, &kCFTypeArrayCallBacks);
    Boolean registered = SCDynamicStoreSetNotificationKeys(_store, keys, patterns);
    CFRelease(keys);
    CFRelease(patterns);
    if (!registered) return nil;
    _queue = dispatch_queue_create("dev.localgate.system-proxy", DISPATCH_QUEUE_SERIAL);
    if (!SCDynamicStoreSetDispatchQueue(_store, _queue)) return nil;
    return self;
}

- (void)stop {
    if (_store != NULL && _queue != nil) {
        SCDynamicStoreSetDispatchQueue(_store, NULL);
        dispatch_sync_f(_queue, NULL, dispatch_barrier_complete);
    }
    _callback = NULL;
    _context = NULL;
}

- (void)dealloc {
    [self stop];
    if (_store != NULL) CFRelease(_store);
}
@end

void *lg_system_proxy_monitor_start(LgProxyChangeCallback callback, void *context) {
    LgSystemProxyMonitor *monitor = [[LgSystemProxyMonitor alloc] initWithCallback:callback context:context];
    return monitor == nil ? NULL : (__bridge_retained void *)monitor;
}

void lg_system_proxy_monitor_stop(void *monitor) {
    if (monitor == NULL) return;
    LgSystemProxyMonitor *instance = (__bridge_transfer LgSystemProxyMonitor *)monitor;
    [instance stop];
}

static uint64_t fnv1a_bytes(const uint8_t *bytes, size_t length) {
    uint64_t hash = 1469598103934665603ULL;
    for (size_t index = 0; index < length; index++) {
        hash ^= bytes[index];
        hash *= 1099511628211ULL;
    }
    return hash;
}

uint64_t lg_system_proxy_configuration_token(void) {
    CFDictionaryRef settings = CFNetworkCopySystemProxySettings();
    if (settings == NULL) return 0;
    CFDataRef data = CFPropertyListCreateData(kCFAllocatorDefault, settings, kCFPropertyListBinaryFormat_v1_0, 0, NULL);
    CFRelease(settings);
    if (data == NULL) return 0;
    uint64_t token = fnv1a_bytes(CFDataGetBytePtr(data), (size_t)CFDataGetLength(data));
    CFRelease(data);
    return token;
}

void *lg_system_proxy_snapshot_create(void) {
    return (void *)CFNetworkCopySystemProxySettings();
}

void lg_system_proxy_snapshot_release(void *snapshot) {
    if (snapshot != NULL) CFRelease((CFTypeRef)snapshot);
}

static int copy_cf_string(CFStringRef value, char *buffer, size_t capacity) {
    if (value == NULL || buffer == NULL || capacity == 0) return 0;
    return CFStringGetCString(value, buffer, capacity, kCFStringEncodingUTF8) ? 1 : 0;
}

typedef struct {
    CFArrayRef proxies;
    CFErrorRef error;
    Boolean completed;
} LgPacResult;

static void pac_completed(void *client, CFArrayRef proxy_list, CFErrorRef error) {
    LgPacResult *result = (LgPacResult *)client;
    if (proxy_list != NULL) result->proxies = (CFArrayRef)CFRetain(proxy_list);
    if (error != NULL) result->error = (CFErrorRef)CFRetain(error);
    result->completed = true;
}

static CFArrayRef execute_pac_url(CFURLRef pac_url, CFURLRef target) {
    LgPacResult result = { NULL, NULL, false };
    CFStreamClientContext context = { 0, &result, NULL, NULL, NULL };
    CFRunLoopSourceRef source = CFNetworkExecuteProxyAutoConfigurationURL(pac_url, target, pac_completed, &context);
    if (source == NULL) return NULL;
    CFRunLoopRef run_loop = CFRunLoopGetCurrent();
    CFRunLoopAddSource(run_loop, source, kCFRunLoopDefaultMode);
    CFAbsoluteTime deadline = CFAbsoluteTimeGetCurrent() + 30.0;
    while (!result.completed && CFAbsoluteTimeGetCurrent() < deadline) {
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, true);
    }
    if (!result.completed) CFRunLoopSourceInvalidate(source);
    CFRelease(source);
    if (result.error != NULL) CFRelease(result.error);
    return result.proxies;
}

static CFArrayRef expand_pac_if_needed(CFArrayRef proxies, CFURLRef target) {
    if (proxies == NULL || CFArrayGetCount(proxies) == 0) return NULL;
    CFDictionaryRef first = (CFDictionaryRef)CFArrayGetValueAtIndex(proxies, 0);
    CFStringRef type = first == NULL ? NULL : (CFStringRef)CFDictionaryGetValue(first, kCFProxyTypeKey);
    if (type != NULL && CFEqual(type, kCFProxyTypeAutoConfigurationJavaScript)) {
        CFStringRef script = (CFStringRef)CFDictionaryGetValue(first, kCFProxyAutoConfigurationJavaScriptKey);
        if (script == NULL) return NULL;
        return CFNetworkCopyProxiesForAutoConfigurationScript(script, target, NULL);
    }
    if (type != NULL && CFEqual(type, kCFProxyTypeAutoConfigurationURL)) {
        CFURLRef pac_url = (CFURLRef)CFDictionaryGetValue(first, kCFProxyAutoConfigurationURLKey);
        if (pac_url == NULL) return NULL;
        return execute_pac_url(pac_url, target);
    }
    return (CFArrayRef)CFRetain(proxies);
}

ssize_t lg_system_proxy_routes(void *snapshot, const char *url, LgProxyRoute *routes, size_t capacity) {
    if (snapshot == NULL || url == NULL || routes == NULL || capacity == 0) return -1;
    CFStringRef url_string = CFStringCreateWithCString(kCFAllocatorDefault, url, kCFStringEncodingUTF8);
    if (url_string == NULL) return -2;
    CFURLRef target = CFURLCreateWithString(kCFAllocatorDefault, url_string, NULL);
    CFRelease(url_string);
    if (target == NULL) return -3;

    CFDictionaryRef settings = (CFDictionaryRef)snapshot;
    CFArrayRef initial_proxies = CFNetworkCopyProxiesForURL(target, settings);
    if (initial_proxies == NULL) {
        CFRelease(target);
        return -5;
    }
    CFArrayRef proxies = expand_pac_if_needed(initial_proxies, target);
    CFRelease(initial_proxies);
    CFRelease(target);
    if (proxies == NULL) return -6;

    CFIndex count = CFArrayGetCount(proxies);
    size_t written = 0;
    for (CFIndex index = 0; index < count && written < capacity; index++) {
        CFDictionaryRef proxy = (CFDictionaryRef)CFArrayGetValueAtIndex(proxies, index);
        if (proxy == NULL) continue;
        CFStringRef type = (CFStringRef)CFDictionaryGetValue(proxy, kCFProxyTypeKey);
        LgProxyRoute *output = &routes[written];
        memset(output, 0, sizeof(*output));
        if (type != NULL && CFEqual(type, kCFProxyTypeNone)) {
            output->kind = 0;
            written++;
            continue;
        }
        if (type != NULL && CFEqual(type, kCFProxyTypeHTTP)) output->kind = 1;
        else if (type != NULL && CFEqual(type, kCFProxyTypeHTTPS)) output->kind = 2;
        else if (type != NULL && CFEqual(type, kCFProxyTypeSOCKS)) output->kind = 3;
        else continue;
        CFStringRef host = (CFStringRef)CFDictionaryGetValue(proxy, kCFProxyHostNameKey);
        CFNumberRef port = (CFNumberRef)CFDictionaryGetValue(proxy, kCFProxyPortNumberKey);
        int port_value = 0;
        if (port == NULL || !CFNumberGetValue(port, kCFNumberIntType, &port_value) || port_value <= 0 || port_value > UINT16_MAX || !copy_cf_string(host, output->host, sizeof(output->host))) continue;
        output->port = (uint16_t)port_value;
        written++;
    }
    CFRelease(proxies);
    return (ssize_t)written;
}
