#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN
@interface WWProjectSyncViewController : UIViewController
- (instancetype)initWithDirectory:(NSURL *)workstationDirectory
                       pairingLink:(nullable NSString *)link
                            onClose:(void (^)(NSString * _Nullable link))onClose;
@end
NS_ASSUME_NONNULL_END
