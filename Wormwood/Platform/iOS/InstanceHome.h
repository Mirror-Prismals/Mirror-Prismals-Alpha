#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN
// output belongs to the world; sessionUser belongs to the chosen DAW project.
typedef void (^WWMobileLaunch)(NSString *instance, NSURL *output, NSURL *sessionUser, BOOL dawOnly);
@interface WWInstanceHome : UIViewController
- (instancetype)initWithLaunch:(WWMobileLaunch)launch;
@end
void ww_ios_select_instance(NSString *instance, NSURL *sessionUser);
NSURL *ww_ios_default_output(void);
NS_ASSUME_NONNULL_END
