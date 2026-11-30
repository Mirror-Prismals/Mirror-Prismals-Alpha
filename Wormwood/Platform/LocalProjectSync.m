#import "LocalProjectSync.h"
#import <Network/Network.h>
#import <Security/SecProtocolOptions.h>
#import <Security/SecProtocolMetadata.h>
#import <Security/SecRandom.h>
#include <arpa/inet.h>
#include <ifaddrs.h>
#include <net/if.h>

static const uint32_t maxBody = 72 * 1024 * 1024;
static const uint16_t pairingCipher = TLS_PSK_WITH_AES_128_GCM_SHA256;
typedef void (^FrameReply)(uint8_t tag, NSData * _Nullable body);

static BOOL privateIPv4(NSString *host) {
    struct in_addr address;
    if (inet_pton(AF_INET, host.UTF8String, &address) != 1) return NO;
    uint32_t ip = ntohl(address.s_addr);
    return (ip >> 24) == 10 || (ip >> 20) == 0xAC1 || (ip >> 16) == 0xC0A8;
}

static NSData *pairingKey(NSString *value) {
    if (value.length != 64) return nil;
    uint8_t bytes[32];
    for (NSUInteger i = 0; i < sizeof bytes; i++) {
        uint8_t pair[2];
        for (NSUInteger j = 0; j < 2; j++) {
            unichar c = [value characterAtIndex:i * 2 + j];
            if (c >= '0' && c <= '9') pair[j] = (uint8_t)(c - '0');
            else if (c >= 'a' && c <= 'f') pair[j] = (uint8_t)(c - 'a' + 10);
            else return nil;
        }
        bytes[i] = pair[0] * 16 + pair[1];
    }
    return [NSData dataWithBytes:bytes length:sizeof bytes];
}

static NSURLComponents *pairingLink(NSString *text) {
    if (text.length > 128) return nil;
    NSURLComponents *url = [NSURLComponents componentsWithString:[text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet]];
    if (![url.scheme isEqualToString:@"mirror-sync"] || !url.host || !privateIPv4(url.host) ||
        url.port.integerValue < 1 || url.port.integerValue > 65535 ||
        ![url.percentEncodedPath isEqualToString:@"/"] || url.user || url.password ||
        url.query || !pairingKey(url.percentEncodedFragment)) return nil;
    return url;
}

BOOL WWIsProjectSyncLink(NSString *link) { return pairingLink(link) != nil; }

BOOL WWIsLocalRemoteLink(NSString *link) {
    if (link.length > 256) return NO;
    NSURLComponents *url = [NSURLComponents componentsWithString:link];
    struct in_addr address;
    if (!url || ![url.scheme isEqualToString:@"http"] || !url.host ||
        inet_pton(AF_INET, url.host.UTF8String, &address) != 1 ||
        url.port.integerValue < 1 || url.port.integerValue > 65535 ||
        url.user || url.password || url.query ||
        ![url.percentEncodedPath isEqualToString:@"/"] || url.percentEncodedFragment.length != 48)
        return NO;
    uint32_t ip = ntohl(address.s_addr);
    if (!privateIPv4(url.host) && (ip >> 24) != 127 && (ip >> 16) != 0xA9FE) return NO;
    for (NSUInteger i = 0; i < url.percentEncodedFragment.length; i++) {
        unichar c = [url.percentEncodedFragment characterAtIndex:i];
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return NO;
    }
    return YES;
}


static dispatch_data_t dispatchData(NSData *data) {
    return dispatch_data_create(data.bytes, data.length, dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), DISPATCH_DATA_DESTRUCTOR_DEFAULT);
}

static nw_parameters_t protectedParameters(NSData *key) {
    return nw_parameters_create_secure_tcp(^(nw_protocol_options_t options) {
        sec_protocol_options_t tls = nw_tls_copy_sec_protocol_options(options);
        sec_protocol_options_set_min_tls_protocol_version(tls, tls_protocol_version_TLSv12);
        sec_protocol_options_set_max_tls_protocol_version(tls, tls_protocol_version_TLSv12);
        sec_protocol_options_append_tls_ciphersuite(tls, (tls_ciphersuite_t)pairingCipher);
        NSData *identity = [@"Mirror project sync v1" dataUsingEncoding:NSUTF8StringEncoding];
        sec_protocol_options_add_pre_shared_key(tls, dispatchData(key), dispatchData(identity));
    }, NW_PARAMETERS_DEFAULT_CONFIGURATION);
}

static BOOL pairedConnection(nw_connection_t connection) {
    nw_protocol_metadata_t metadata = nw_connection_copy_protocol_metadata(connection, nw_protocol_copy_tls_definition());
    if (!metadata) return NO;
    sec_protocol_metadata_t tls = nw_tls_copy_sec_protocol_metadata(metadata);
    return tls && sec_protocol_metadata_get_negotiated_tls_ciphersuite(tls) == pairingCipher;
}

static void sendFrame(nw_connection_t connection, uint8_t tag, NSData *body, nw_connection_send_completion_t completion) {
    uint32_t size = htonl((uint32_t)body.length);
    uint8_t header[5] = {tag};
    memcpy(header+1, &size, sizeof size);
    dispatch_data_t data = dispatchData([NSData dataWithBytes:header length:sizeof header]);
    if (body.length) data = dispatch_data_create_concat(data, dispatchData(body));
    nw_connection_send(connection, data, NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT, true, completion);
}

static void receiveBody(nw_connection_t connection, uint8_t tag, NSMutableData *body, uint32_t remaining, FrameReply reply) {
    if (!remaining) { reply(tag, body); return; }
    uint32_t chunk = MIN(remaining, 256 * 1024);
    nw_connection_receive(connection, 1, chunk, ^(dispatch_data_t data, nw_content_context_t context, bool complete, nw_error_t error) {
        if (error || !data || !dispatch_data_get_size(data)) { reply(0, nil); return; }
        const void *bytes;
        size_t size;
        dispatch_data_t contiguous = dispatch_data_create_map(data, &bytes, &size);
        [body appendBytes:bytes length:size];
        (void)contiguous;
        receiveBody(connection, tag, body, remaining-(uint32_t)size, reply);
    });
}

static void receiveFrame(nw_connection_t connection, FrameReply reply) {
    nw_connection_receive(connection, 5, 5, ^(dispatch_data_t data, nw_content_context_t context, bool complete, nw_error_t error) {
        if (error || !data || dispatch_data_get_size(data) != 5) { reply(0, nil); return; }
        const void *bytes;
        size_t size;
        dispatch_data_t contiguous = dispatch_data_create_map(data, &bytes, &size);
        uint8_t tag = ((const uint8_t *)bytes)[0];
        uint32_t count;
        memcpy(&count, (const uint8_t *)bytes+1, sizeof count);
        (void)contiguous;
        count = ntohl(count);
        if (count > maxBody) { reply(0, nil); return; }
        receiveBody(connection, tag, [NSMutableData data], count, reply);
    });
}

void WWRequestProjectSync(NSString *link, WWProjectSyncOperation operation, NSData *body, WWProjectSyncReply reply) {
    NSURLComponents *url = pairingLink(link);
    if (!url || body.length > maxBody) { reply(nil, @"Invalid pairing link or project too large."); return; }
    nw_endpoint_t endpoint = nw_endpoint_create_host(url.host.UTF8String, url.port.stringValue.UTF8String);
    nw_connection_t connection = nw_connection_create(endpoint, protectedParameters(pairingKey(url.percentEncodedFragment)));
    dispatch_queue_t queue = dispatch_queue_create("net.prismals.project-sync.client", DISPATCH_QUEUE_SERIAL);
    nw_connection_set_queue(connection, queue);
    __block BOOL finished = NO;
    __block BOOL connected = NO;
    void (^finish)(NSData *, NSString *) = ^(NSData *data, NSString *error) {
        if (finished) return;
        finished = YES;
        nw_connection_set_state_changed_handler(connection, nil);
        nw_connection_cancel(connection);
        dispatch_async(dispatch_get_main_queue(), ^{ reply(data, error); });
    };
    nw_connection_set_state_changed_handler(connection, ^(nw_connection_state_t state, nw_error_t error) {
        if (state == nw_connection_state_ready) {
            connected = YES;
            if (!pairedConnection(connection)) { finish(nil, @"Desktop identity could not be verified."); return; }
            nw_connection_set_state_changed_handler(connection, nil);
            sendFrame(connection, operation, body, ^(nw_error_t sendError) {
                if (sendError) { finish(nil, @"Could not send to the desktop."); return; }
                receiveFrame(connection, ^(uint8_t tag, NSData *answer) {
                    if (tag == 0 && answer) finish(answer, nil);
                    else finish(nil, (tag == 1 ? [[NSString alloc] initWithData:answer encoding:NSUTF8StringEncoding] : nil) ?: @"The desktop closed the connection.");
                });
            });
        } else if (state == nw_connection_state_failed || state == nw_connection_state_cancelled) {
            finish(nil, @"Connection failed. Use a fresh iPhone pairing link and check that both devices are on the same network.");
        }
    });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 10*NSEC_PER_SEC), queue, ^{
        if (!connected) finish(nil, @"No connection. Check the Wi‑Fi and scan a fresh pairing code.");
    });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 90*NSEC_PER_SEC), queue, ^{ finish(nil, @"The desktop did not answer in time."); });
    nw_connection_start(connection);
}

#if TARGET_OS_OSX
static NSString *localAddress(void) {
    struct ifaddrs *list;
    if (getifaddrs(&list) != 0) return nil;
    NSString *result = nil;
    for (struct ifaddrs *it = list; it; it = it->ifa_next) {
        if (!it->ifa_addr || it->ifa_addr->sa_family != AF_INET || !(it->ifa_flags & IFF_RUNNING) ||
            strncmp(it->ifa_name, "en", 2) != 0) continue;
        const struct sockaddr_in *address = (const struct sockaddr_in *)it->ifa_addr;
        char buffer[INET_ADDRSTRLEN];
        if (!inet_ntop(AF_INET, &address->sin_addr, buffer, sizeof buffer)) continue;
        NSString *ip = @(buffer);
        if (!privateIPv4(ip)) continue;
        result = ip;
        if (strcmp(it->ifa_name, "en0") == 0) break;
    }
    freeifaddrs(list);
    return result;
}

@interface WWLocalProjectHost ()
@property nw_listener_t listener;
@property nw_connection_t peer;
@property dispatch_queue_t queue;
@property NSURLSession *loopback;
@property NSURLComponents *base;
@property NSString *authorization;
@end

@implementation WWLocalProjectHost
- (instancetype)initWithLoopbackLink:(NSString *)link ready:(void (^)(NSString *, NSString *))ready {
    self = [super init];
    if (!self) return nil;
    NSURLComponents *base = [NSURLComponents componentsWithString:link];
    NSString *host = localAddress();
    uint8_t randomKey[32];
    if (![base.scheme isEqualToString:@"http"] || ![base.host isEqualToString:@"127.0.0.1"] || !base.port ||
        base.fragment.length != 48 || !host || SecRandomCopyBytes(kSecRandomDefault, sizeof randomKey, randomKey) != errSecSuccess) {
        ready(nil, @"Connect this Mac to the same local network as your iPhone.");
        return self;
    }
    self.authorization = [@"Bearer " stringByAppendingString:base.fragment];
    base.fragment = nil;
    self.base = base;
    self.queue = dispatch_queue_create("net.prismals.project-sync.host", DISPATCH_QUEUE_SERIAL);
    self.loopback = [NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.ephemeralSessionConfiguration];
    NSMutableString *secret = [NSMutableString stringWithCapacity:64];
    for (NSUInteger i = 0; i < sizeof randomKey; i++) [secret appendFormat:@"%02x",randomKey[i]];
    nw_parameters_t params = protectedParameters([NSData dataWithBytes:randomKey length:sizeof randomKey]);
    nw_parameters_set_local_endpoint(params, nw_endpoint_create_host(host.UTF8String, "0"));
    self.listener = nw_listener_create(params);
    if (!self.listener) { ready(nil, @"The Mac could not start local project sync."); return self; }
    nw_listener_set_queue(self.listener, self.queue);
    __weak WWLocalProjectHost *owner = self;
    nw_listener_set_state_changed_handler(self.listener, ^(nw_listener_state_t state, nw_error_t error) {
        if (state == nw_listener_state_ready) {
            uint16_t port = nw_listener_get_port(owner.listener);
            NSString *url = [NSString stringWithFormat:@"mirror-sync://%@:%u/#%@",host,port,secret];
            ready(url, nil);
        } else if (state == nw_listener_state_failed) {
            ready(nil, @"The Mac could not start local project sync.");
        }
    });
    nw_listener_set_new_connection_handler(self.listener, ^(nw_connection_t connection) { [owner accept:connection]; });
    nw_listener_start(self.listener);
    return self;
}

- (void)accept:(nw_connection_t)peer {
    if (self.peer) { nw_connection_cancel(peer); return; }
    self.peer = peer;
    nw_connection_set_queue(peer, self.queue);
    __weak WWLocalProjectHost *owner = self;
    nw_connection_set_state_changed_handler(peer, ^(nw_connection_state_t state, nw_error_t error) {
        if (state == nw_connection_state_failed || state == nw_connection_state_cancelled) [owner endPeer:peer];
        if (state != nw_connection_state_ready) return;
        if (!pairedConnection(peer)) { [owner endPeer:peer]; return; }
        receiveFrame(peer, ^(uint8_t tag, NSData *body) { [owner forward:tag body:body peer:peer]; });
    });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 90*NSEC_PER_SEC), self.queue, ^{ [owner endPeer:peer]; });
    nw_connection_start(peer);
}

- (void)endPeer:(nw_connection_t)peer {
    if (peer != self.peer) return;
    self.peer = nil;
    nw_connection_set_state_changed_handler(peer, nil);
    nw_connection_cancel(peer);
}

- (void)forward:(uint8_t)tag body:(NSData *)body peer:(nw_connection_t)peer {
    NSString *route;
    switch (tag) {
        case WWProjectSyncHistory: route = @"/history"; break;
        case WWProjectSyncPull: route = @"/session"; break;
        case WWProjectSyncSend: route = @"/session-update"; break;
        default: [self endPeer:peer]; return;
    }
    BOOL sending = tag == WWProjectSyncSend;
    if (peer != self.peer || !body || sending != (body.length > 0)) { [self endPeer:peer]; return; }
    NSURLComponents *url = [self.base copy];
    url.path = route;
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:url.URL];
    [request setValue:self.authorization forHTTPHeaderField:@"Authorization"];
    request.timeoutInterval = 65;
    if (sending) {
        request.HTTPMethod = @"POST";
        [request setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
        request.HTTPBody = body;
    }
    __weak WWLocalProjectHost *owner = self;
    dispatch_queue_t queue = self.queue;
    [[self.loopback dataTaskWithRequest:request completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        dispatch_async(queue, ^{
            if (owner.peer != peer) return;
            BOOL ok = !error && ((NSHTTPURLResponse *)response).statusCode == 200 && data && data.length <= maxBody;
            NSData *answer = ok ? data : [@"The desktop could not complete the request." dataUsingEncoding:NSUTF8StringEncoding];
            sendFrame(peer, ok ? 0 : 1, answer, ^(nw_error_t sendError) { [owner endPeer:peer]; });
        });
    }] resume];
}

- (void)stop {
    if (!self.queue) return;
    dispatch_sync(self.queue, ^{
        if (self.listener) {
            nw_listener_set_new_connection_handler(self.listener, nil);
            nw_listener_set_state_changed_handler(self.listener, nil);
            nw_listener_cancel(self.listener);
            self.listener = nil;
        }
        if (self.peer) [self endPeer:self.peer];
        [self.loopback invalidateAndCancel];
    });
}
@end
#endif
