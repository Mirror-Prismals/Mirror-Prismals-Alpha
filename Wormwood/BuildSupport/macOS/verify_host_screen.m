// Uses an isolated native window; never opens or writes user sessions.
#import "../../Render/PauseMenu.m"
#import <Vision/Vision.h>
static void check(BOOL value,const char *message){if(!value){fprintf(stderr,"FAIL: %s\n",message);exit(1);}}

static NSEvent *backgroundClick(NSWindow *window) {
    return [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSZeroPoint modifierFlags:0
        timestamp:0 windowNumber:window.windowNumber context:nil eventNumber:0 clickCount:1 pressure:1];
}

@interface MirrorHostViewWithoutClipboard : MirrorHostView @end
@implementation MirrorHostViewWithoutClipboard
- (void)copyPhoneLink:(id)sender {}
@end

static void checkProjectPairingCode(void) {
    NSString *link = @"mirror-sync://192.168.100.100:65535/#0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    check(WWIsProjectSyncLink(link), "fixture uses the iPhone pairing parser");
    MirrorHostView *view = [[MirrorHostViewWithoutClipboard alloc] initWithFrame:NSMakeRect(0,0,380,445)];
    view.phoneLink = link;
    [view showPhoneLink];
    view.phonePairingWindow.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    MirrorProjectPairingCodeView *codeView = nil;
    for (NSView *child in view.phonePairingWindow.contentView.subviews) {
        if ([child isKindOfClass:MirrorProjectPairingCodeView.class]) codeView = (MirrorProjectPairingCodeView *)child;
    }
    check(codeView != nil, "real pairing window contains the QR view");
    [view.phonePairingWindow displayIfNeeded];
    NSBitmapImageRep *capture = [codeView bitmapImageRepForCachingDisplayInRect:codeView.bounds];
    [codeView cacheDisplayInRect:codeView.bounds toBitmapImageRep:capture];

    CIFilter *filter = [CIFilter filterWithName:@"CIQRCodeGenerator"];
    [filter setValue:[link dataUsingEncoding:NSUTF8StringEncoding] forKey:@"inputMessage"];
    const NSInteger modules = (NSInteger)CGRectGetWidth(filter.outputImage.extent);
    NSInteger firstX = capture.pixelsWide, firstY = capture.pixelsHigh, lastX = -1, lastY = -1;
    check(capture.bitsPerSample == 8 && capture.samplesPerPixel >= 3, "display capture has 8-bit RGB channels");
    for (NSInteger y = 0; y < capture.pixelsHigh; y++) {
        for (NSInteger x = 0; x < capture.pixelsWide; x++) {
            NSUInteger pixel[8];
            [capture getPixel:pixel atX:x y:y];
            check((pixel[0] == 0 || pixel[0] == 255) && pixel[0] == pixel[1] && pixel[1] == pixel[2],
                  "drawn QR uses only black and white pixels");
            if (pixel[0] == 0) {
                firstX = MIN(firstX, x); lastX = MAX(lastX, x);
                firstY = MIN(firstY, y); lastY = MAX(lastY, y);
            }
        }
    }
    NSInteger size = lastX - firstX + 1;
    NSInteger modulePixels = MIN(capture.pixelsWide, capture.pixelsHigh) / (modules + 8);
    check(modules > 0 && modulePixels > 0 && size > 0 && size % modulePixels == 0 && size == lastY - firstY + 1,
          "drawn QR uses whole backing pixels per module");
    NSInteger border = 4 * modulePixels;
    check(firstX >= border && firstY >= border && capture.pixelsWide - 1 - lastX >= border &&
          capture.pixelsHigh - 1 - lastY >= border, "all four sides have a four-module white border in dark mode");
    for (NSInteger y = firstY; y <= lastY; y++) {
        for (NSInteger x = firstX; x <= lastX; x++) {
            NSUInteger pixel[8], module[8];
            [capture getPixel:pixel atX:x y:y];
            [capture getPixel:module atX:x - (x - firstX) % modulePixels y:y - (y - firstY) % modulePixels];
            check(pixel[0] == module[0], "no module contains an unevenly scaled edge");
        }
    }

    VNDetectBarcodesRequest *request = [VNDetectBarcodesRequest new];
    request.symbologies = @[VNBarcodeSymbologyQR];
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:capture.CGImage options:@{}];
    check([handler performRequests:@[request] error:nil], "Vision reads the displayed pairing image");
    check(request.results.count == 1 && [request.results.firstObject.payloadStringValue isEqualToString:link],
          "displayed pairing image decodes to the exact original link");
    [view stopPhonePairing];
}

int main(void){@autoreleasepool{
 NSString *pairing=@"http://127.0.0.1:18749/#0123456789abcdef0123456789abcdef0123456789abcdef";
 NSString *web=@"https://mirror.prismals.net/#local-host=0123456789abcdef0123456789abcdef0123456789abcdef";
 NSString *preview=@"http://127.0.0.1:8770/?local-preview=1&plugin-queue=1#local-host=0123456789abcdef0123456789abcdef0123456789abcdef&resume=1";
 check([hostLocalWebDAWURL(pairing,NO).absoluteString isEqualToString:web],"production URL uses the local token in its fragment");
 check([hostLocalWebDAWURL(pairing,YES).absoluteString isEqualToString:preview],"explicit preview launches the local Web DAW");
 check(hostLocalWebDAWURL([pairing stringByReplacingOccurrencesOfString:@"18749" withString:@"18750"],YES)==nil,"reject unexpected listener ports");
 check(hostLocalWebDAWURL([pairing substringToIndex:pairing.length-1],NO)==nil,"reject incomplete tokens");
 check(hostLocalWebDAWURL([pairing.uppercaseString stringByReplacingOccurrencesOfString:@"HTTP" withString:@"http"],NO)==nil,"reject invalid token characters");
 [NSApplication sharedApplication];[NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];[NSApp finishLaunching];
 NSWindow *original=[[NSWindow alloc]initWithContentRect:NSMakeRect(100,100,1000,700) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
 [original makeKeyAndOrderFront:nil];[NSApp activateIgnoringOtherApps:YES];
 [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.15]];
 checkProjectPairingCode();
 for(int i=0;i<3;i++){
  ww_host_screen_begin(pairing.UTF8String);
  check(!original.visible&&hostWindow.visible,"only hosting surface visible");
  check(!ww_host_screen_poll(),"hosting stays open");
  NSURL *localURL=hostView.localWebDAWURL;
  check(hostView.localButton.enabled&&localURL!=nil,"local browser button is available as soon as hosting begins");
  check(NSContainsRect(hostView.bounds,hostView.localButton.frame)&&!NSIntersectsRect(hostView.localButton.frame,hostView.relayButton.frame),"local and relay actions fit without overlap");
  check(hostView.remoteState==0&&[hostView.relayButton.title isEqualToString:@"Enable internet sync"],"internet sync is initially opt-in");
  [hostView.relayButton performClick:nil];
  check(!hostView.finished&&ww_host_screen_action()==1,"relay button requests a toggle without returning to the game");
  check(ww_host_screen_action()==0,"relay action is consumed once");
  ww_host_screen_state(1);check([hostView.relayButton.title isEqualToString:@"Disable internet sync"],"connecting relay can be cancelled");
  ww_host_screen_link("https://mirror.prismals.net/?sync-preview=1#host=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&claim=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb&key=cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc");
  check(hostView.remoteState==2&&[hostView.pairingURL hasPrefix:@"https://mirror.prismals.net/"],"ready state uses the encrypted link");
  check([hostView.localWebDAWURL isEqual:localURL],"an encrypted link never replaces the local Web DAW target");
  ww_host_screen_local(pairing.UTF8String);
  ww_host_screen_state(3);check([hostView.relayButton.title isEqualToString:@"Retry internet sync"]&&[hostView.pairingURL hasPrefix:@"http://127.0.0.1:"],"failed relay retains only the local link and can retry");
  ww_host_screen_state(0);
  NSBitmapImageRep *image=[hostView bitmapImageRepForCachingDisplayInRect:hostView.bounds];[hostView cacheDisplayInRect:hostView.bounds toBitmapImageRep:image];
  if(i==0)[[image representationUsingType:NSBitmapImageFileTypePNG properties:@{}]writeToFile:@"/tmp/mirror-host-screen.png" atomically:YES];
  [hostView mouseDown:backgroundClick(hostWindow)];check(ww_host_screen_poll(),"click returns to application");
  ww_host_screen_end();check(original.visible&&hostWindow==nil,"original window restored");
 }
 ww_live_host_show(pairing.UTF8String);
 check(original.visible&&liveHostWindow.visible&&![NSApp modalWindow],"foreground controls open alongside the original window without a modal loop");
 check(liveHostView.localButton.enabled&&liveHostView.phoneButton.enabled&&liveHostView.stopButton.enabled,"all local hosting controls are ready");
 check(NSContainsRect(liveHostView.bounds,liveHostView.stopButton.frame)&&!NSIntersectsRect(liveHostView.localButton.frame,liveHostView.phoneButton.frame),"buttons fit the compact panel");
 [liveHostView mouseDown:backgroundClick(liveHostWindow)];check(liveHostWindow.visible&&ww_live_host_action()==0,"clicking the panel background leaves hosting alone");
 [liveHostView.relayButton performClick:nil];check(ww_live_host_action()==1&&ww_live_host_action()==0,"foreground relay toggle is read once");
 ww_live_host_state(1);check([liveHostView.relayButton.title isEqualToString:@"Disable internet sync"],"foreground relay state is reflected");
 ww_live_host_link("https://mirror.prismals.net/?sync-preview=1#host=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&claim=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb&key=cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc");
 NSURL *liveLocalURL=liveHostView.localWebDAWURL;
 MirrorLiveHostPanel *firstPanel=liveHostWindow;
 [liveHostWindow performClose:nil];
 check(!liveHostWindow.visible&&original.visible&&ww_live_host_action()==0,"closing controls keeps the workstation and hosting active");
 NSString *phonePairing=@"mirror-sync://192.168.100.100:65535/#0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
 liveHostView.phonePairingResult=@[phonePairing,@""];
 check(ww_live_host_action()==0&&[liveHostView.phoneLink isEqualToString:phonePairing]&&!liveHostView.phonePairingWindow,"a finished phone pairing stays available without opening a QR window while controls are closed");
 ww_live_host_show(pairing.UTF8String);
 check(liveHostWindow==firstPanel&&liveHostWindow.visible&&liveHostView.remoteState==2,"Manage Hosting reopens the existing controls without resetting the relay");
 check([liveHostView.localWebDAWURL isEqual:liveLocalURL]&&[liveHostView.phoneLink isEqualToString:phonePairing],"reopening keeps both local pairing routes");
 NSEvent *escape=[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:liveHostWindow.windowNumber context:nil characters:@"\033" charactersIgnoringModifiers:@"\033" isARepeat:NO keyCode:53];
 [liveHostView keyDown:escape];
 check(!liveHostWindow.visible&&original.visible&&ww_live_host_action()==0,"Escape hides only the controls");
 ww_live_host_show(pairing.UTF8String);
 [liveHostView.relayButton performClick:nil];[liveHostView.stopButton performClick:nil];
 check(ww_live_host_action()==2&&ww_live_host_action()==0,"Stop Hosting takes priority and is sent once");
 ww_live_host_end();check(original.visible&&!liveHostWindow&&!liveHostView,"stopping releases the controls and leaves the workstation visible");
 [original orderOut:nil];puts("host controls: rendered iPhone QR decode, foreground and Sleep windows, local links, and internet opt-in passed");
}return 0;}
