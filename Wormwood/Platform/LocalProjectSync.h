#import <Foundation/Foundation.h>
#import <TargetConditionals.h>

NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(uint8_t, WWProjectSyncOperation) {
    WWProjectSyncHistory = 1,
    WWProjectSyncPull = 2,
    WWProjectSyncSend = 3,
};
typedef void (^WWProjectSyncReply)(NSData * _Nullable data, NSString * _Nullable error);
BOOL WWIsProjectSyncLink(NSString *link);
// HTTP controller pairing stays on literal LAN/loopback addresses; no DNS.
BOOL WWIsLocalRemoteLink(NSString *link);
void WWRequestProjectSync(NSString *link, WWProjectSyncOperation operation, NSData * _Nullable body, WWProjectSyncReply reply);

#if TARGET_OS_OSX
@interface WWLocalProjectHost : NSObject
// The loopback link stays on this Mac. "ready" receives the separate LAN link
// from the listener queue, or synchronously if startup fails.
- (instancetype)initWithLoopbackLink:(NSString *)link ready:(void (^)(NSString * _Nullable, NSString * _Nullable))ready;
- (void)stop;
@end
#endif
NS_ASSUME_NONNULL_END
