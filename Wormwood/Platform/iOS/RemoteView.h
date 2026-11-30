#import <UIKit/UIKit.h>
@interface WWRemoteView:UIView
@property(nonatomic,copy)void(^onExit)(void);
-(void)disconnect;
@end
