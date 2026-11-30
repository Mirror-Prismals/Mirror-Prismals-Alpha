// Cocoa adapter conformance only. Product navigation is tested in
// Platform/PauseMenu.rs; this fixture is not a second menu definition.
#import "../../Render/PauseMenu.m"
@interface MirrorSilentPauseMusic : MirrorPauseMusic @end
@implementation MirrorSilentPauseMusic
-(void)setVisible:(BOOL)visible path:(NSString *)path {self.wanted=visible;}
@end
static void check(BOOL pass,NSString *message){if(!pass){NSLog(@"FAIL: %@",message);exit(1);}}
int main(int argc,const char **argv){@autoreleasepool{
    check(NSProcessInfo.processInfo.environment[@"WORMWOOD_SETTINGS_DIRECTORY"].isAbsolutePath,@"isolated settings");
    [NSApplication sharedApplication];ww_pause_assets(argv[1]);pauseMusic=[MirrorSilentPauseMusic new];
    NSWindow *window=[[NSWindow alloc]initWithContentRect:NSMakeRect(0,0,argc>2?1100:640,argc>2?900:600) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    const char *frame="{\"heading\":\"PAUSED\",\"rows\":[{\"label\":\"BACK TO WORKSTATION\",\"action\":1,\"rect\":[90,250,460,38],\"selected\":true,\"enabled\":true}],\"clip\":[0,246,640,300],\"logo\":[250,24,140,140],\"brand\":[0,165,640,35],\"title\":[0,202,640,35],\"help\":\"\",\"help_rect\":[0,0,1,1],\"footer\":[0,558,640,28],\"notice\":\"\"}";
    NSString *generated=nil;
    if(argc>2){generated=[NSString stringWithContentsOfFile:[NSString stringWithUTF8String:argv[2]] encoding:NSUTF8StringEncoding error:nil];check(generated!=nil,@"read shared model frame");frame=generated.UTF8String;}
    NSDictionary *expected=[NSJSONSerialization JSONObjectWithData:[[NSString stringWithUTF8String:frame] dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
    check(ww_pause_present((__bridge void *)window,true,frame),@"shared frame accepted");
    MirrorPauseMenu *menu=objc_getAssociatedObject(window,&pauseAssociation);
    check(menu!=nil&&menu.subviews.count==0,@"custom drawn adapter has no native widgets");
    check([menu.framePacket[@"rows"] count]==[expected[@"rows"] count],@"adapter preserves shared rows");
    if(argc>3){NSBitmapImageRep *image=[menu bitmapImageRepForCachingDisplayInRect:menu.bounds];[menu cacheDisplayInRect:menu.bounds toBitmapImageRep:image];check([[image representationUsingType:NSBitmapImageFileTypePNG properties:@{}]writeToFile:[NSString stringWithUTF8String:argv[3]] atomically:YES],@"save rendered model");}
    for(int i=0;i<40;i++)[menu enqueue:@{@"type":@"key",@"key":@"down",@"modified":@NO,@"repeat":@NO}];
    uint8_t bytes[16384];size_t n=ww_pause_events((__bridge void *)window,bytes,sizeof(bytes));
    check(n>0&&n<sizeof(bytes),@"bounded event packet");
    NSArray *events=[NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:bytes length:n] options:0 error:nil];
    check(events.count==32,@"event queue is bounded");
    check([events[0][@"key"] isEqual:@"down"],@"adapter forwards input instead of choosing actions");
    n=ww_pause_events((__bridge void *)window,bytes,sizeof(bytes));check(n==2,@"events consumed once");
    check(ww_pause_present((__bridge void *)window,false,NULL),@"hide accepted");
    check(objc_getAssociatedObject(window,&pauseAssociation)==nil,@"overlay released");
    puts("Cocoa pause surface conformance passed.");
}return 0;}
