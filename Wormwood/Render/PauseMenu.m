#import <Cocoa/Cocoa.h>
#import "PauseInput.h"
#import <objc/runtime.h>
#import <CoreImage/CoreImage.h>
#import <AVFoundation/AVFoundation.h>
#import "WorkstationAccessPreferences.h"
#include <fcntl.h>
#include <unistd.h>
#import "../Platform/LocalProjectSync.h"
#include <stdatomic.h>
static atomic_bool remotePairRequested;
static NSString *remotePairURL;
static NSWindow *remotePairWindow;
bool ww_remote_take_pair_request(void){return atomic_exchange(&remotePairRequested,false);}
void ww_remote_pairing_url(const char *url){
 NSString *text=[NSString stringWithUTF8String:url];
 dispatch_async(dispatch_get_main_queue(),^{
  remotePairURL=text;
  remotePairWindow=[[NSWindow alloc]initWithContentRect:NSMakeRect(0,0,420,480) styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
  remotePairWindow.title=@"Pair Mirror remote";remotePairWindow.releasedWhenClosed=NO;
  CIFilter *filter=[CIFilter filterWithName:@"CIQRCodeGenerator"];[filter setValue:[text dataUsingEncoding:NSUTF8StringEncoding] forKey:@"inputMessage"];
  CIImage *qr=[filter.outputImage imageByApplyingTransform:CGAffineTransformMakeScale(8,8)];
  NSImageView *image=[[NSImageView alloc]initWithFrame:NSMakeRect(55,140,310,310)];CGImageRef qrImage=[[CIContext context]createCGImage:qr fromRect:qr.extent];image.image=[[NSImage alloc]initWithCGImage:qrImage size:NSMakeSize(310,310)];CGImageRelease(qrImage);[remotePairWindow.contentView addSubview:image];
  NSTextField *label=[[NSTextField alloc]initWithFrame:NSMakeRect(20,20,380,110)];label.stringValue=[@"In Mirror on your phone: Pause → Remote mode → Pair → Scan QR code. Both devices must use the same Wi-Fi.\n\n" stringByAppendingString:text];label.editable=NO;label.selectable=YES;label.bezeled=NO;label.drawsBackground=NO;label.lineBreakMode=NSLineBreakByCharWrapping;label.font=[NSFont systemFontOfSize:12];[remotePairWindow.contentView addSubview:label];
  [remotePairWindow center];[remotePairWindow makeKeyAndOrderFront:nil];
 });
}

// Preferences remain platform services; the menu itself is one custom-drawn
// in-window overlay, with no native buttons, popups, sliders or separate window.
@interface MirrorPauseStack : NSStackView @end
@implementation MirrorPauseStack
-(BOOL)isFlipped {return YES;}
@end
@interface MirrorPauseClip : NSClipView @end
@implementation MirrorPauseClip
-(BOOL)isFlipped {return YES;}
@end
// Graphics preferences belong to the game, independently of the launcher's
// diagnostics directory. Commit both selections atomically.
// Standalone native diagnostics have no engine preference provider.
extern bool ww_preference_directory(unsigned char *,size_t) __attribute__((weak_import));
static NSURL *graphicsFile(void) {
    unsigned char path[4096];
    if(ww_preference_directory && ww_preference_directory(path,sizeof(path))){
        NSString *root=[NSString stringWithUTF8String:(const char *)path];
        return [[NSURL fileURLWithPath:root isDirectory:YES] URLByAppendingPathComponent:@"graphics.plist"];
    }
    // Isolated desktop diagnostics can exercise save/restart without editing
    // the player's preferences.
    NSString *directory=NSProcessInfo.processInfo.environment[@"WORMWOOD_SETTINGS_DIRECTORY"];
    if(directory.isAbsolutePath) return [[NSURL fileURLWithPath:directory isDirectory:YES] URLByAppendingPathComponent:@"graphics.plist"];
    NSURL *support=[[NSFileManager defaultManager] URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject;
    return [[support URLByAppendingPathComponent:@"MirrorPrismals" isDirectory:YES] URLByAppendingPathComponent:@"graphics.plist"];
}
static uint32_t cloudScale=1;
static uint32_t displayMode=1;
static BOOL permissionWindow;
static BOOL permissionHold;
static BOOL activeNative, savedNative, restartRequested, titleRequested;
static void loadGraphics(void) {
    static dispatch_once_t once;
    dispatch_once(&once,^{
        NSDictionary *saved=[NSDictionary dictionaryWithContentsOfURL:graphicsFile()];
        NSInteger scale=[saved[@"cloudDivisor"] integerValue];
        cloudScale=(scale==2 || scale==4)?(uint32_t)scale:1;
        activeNative=savedNative=[saved[@"nativePixels"] boolValue];
        id mode=saved[@"displayMode"];if([mode isKindOfClass:NSNumber.class] && [mode unsignedIntValue]<=2)displayMode=[mode unsignedIntValue];
    });
}
uint32_t ww_display_mode(void) {loadGraphics();return permissionHold?0:displayMode;}
void ww_library_permission_window(void) {
    permissionWindow=YES;permissionHold=YES;
    [NSApp setPresentationOptions:NSApplicationPresentationDefault];
    for(NSWindow *window in NSApp.windows){
        if(window.visible){window.level=NSNormalWindowLevel;
            if(window.styleMask&NSWindowStyleMaskFullScreen)[window toggleFullScreen:nil];
        }
    }
}
void ww_library_permission_complete(void) {permissionHold=NO;}
bool ww_take_library_permission_window(void) {BOOL value=permissionWindow;permissionWindow=NO;return value;}
// Do not request protected resources while preparing the first DAW frame.
// The explanation is presented once the real DAW is visible; denying or
// postponing access keeps the editor usable without starting JACK or scanning.
static atomic_int workstationAccess;
int ww_workstation_access_status(void) { return atomic_load(&workstationAccess); }
bool ww_workstation_input_authorized(void) {
    return [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]==AVAuthorizationStatusAuthorized;
}
void ww_workstation_request_access(void) {
    int expected=0;
    if(!atomic_compare_exchange_strong(&workstationAccess,&expected,1))return;
    if(ww_access_explanation_accepted(NSUserDefaults.standardUserDefaults) && [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]!=AVAuthorizationStatusNotDetermined){
        atomic_store(&workstationAccess,2);
        return;
    }
    dispatch_async(dispatch_get_main_queue(),^{
        NSAlert *alert=[NSAlert new];
        alert.messageText=@"Audio in Mirror";
        alert.informativeText=@"Continue to set up audio. If macOS asks about the microphone, you can decline and still play audio. Microphone access lets you record. Choose Not now to edit without audio.";
        [alert addButtonWithTitle:@"Continue"];
        [alert addButtonWithTitle:@"Not now"];
        void (^finish)(NSModalResponse)=^(NSModalResponse response){
            if(response!=NSAlertFirstButtonReturn){atomic_store(&workstationAccess,3);return;}
            // Storage is resolved before launch. Never open Documents as an
            // audio prerequisite. Only request capture before starting JACK.
            void (^ready)(BOOL)=^(BOOL granted){
                (void)granted;
                ww_access_explanation_accept(NSUserDefaults.standardUserDefaults);
                atomic_store(&workstationAccess,2);
            };
            if([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]==AVAuthorizationStatusNotDetermined){
                [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:ready];
            }else ready(ww_workstation_input_authorized());
        };
        NSWindow *window=NSApp.keyWindow ?: NSApp.mainWindow;
        if(window)[alert beginSheetModalForWindow:window completionHandler:finish];
        else finish([alert runModal]);
    });
}
void ww_workstation_retry_audio_access(void) {
    int expected=3;
    if(atomic_compare_exchange_strong(&workstationAccess,&expected,0))ww_workstation_request_access();
}
static char modeAssociation;
static void fitWidescreenWindow(NSWindow *window) {
    NSScreen *screen = window.screen ?: NSScreen.mainScreen;
    NSSize aspect = NSMakeSize(16, 9);
    NSSize size = NSMakeSize(960, 540);
    if (screen) {
        NSRect available = [window contentRectForFrameRect:screen.visibleFrame];
        CGFloat units = floor(MIN(NSWidth(available) / aspect.width,
                                  NSHeight(available) / aspect.height));
        if (units >= 1) size = NSMakeSize(aspect.width * units, aspect.height * units);
    }
    window.contentAspectRatio = aspect;
    [window setContentSize:size];
    [window center];
}

void ww_apply_window_mode(void *pointer,uint32_t mode) {
    if(!pointer)return;NSWindow *window=(__bridge NSWindow *)pointer;
    // Borderless fills the desktop without entering a Space. Hide system chrome
    // explicitly, including after activation resets presentation options. Hidden
    // prewarmed windows must not change the foreground window's presentation.
    if(window.visible && mode!=2) {
        NSApplicationPresentationOptions options=mode==1
            ? (NSApplicationPresentationAutoHideDock|NSApplicationPresentationAutoHideMenuBar)
            : NSApplicationPresentationDefault;
        if(NSApp.presentationOptions!=options)[NSApp setPresentationOptions:options];
    }
    NSNumber *previous=objc_getAssociatedObject(window,&modeAssociation);
    if(previous && previous.unsignedIntValue==mode)return;
    objc_setAssociatedObject(window,&modeAssociation,@(mode),OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    window.level=NSNormalWindowLevel;
    window.collectionBehavior=NSWindowCollectionBehaviorFullScreenPrimary;
    if(mode!=0)window.contentAspectRatio=NSZeroSize;
    if(mode==2) {
        if(!(window.styleMask&NSWindowStyleMaskFullScreen))[window toggleFullScreen:nil];
    }else{
        if(window.styleMask&NSWindowStyleMaskFullScreen)[window toggleFullScreen:nil];
        window.styleMask=mode==1?NSWindowStyleMaskBorderless:(NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable|NSWindowStyleMaskResizable);
        if(mode==1)[window setFrame:window.screen.frame display:YES];
        else fitWidescreenWindow(window);
    }
}
uint32_t ww_cloud_divisor(void) { loadGraphics();return cloudScale; }
bool ww_game_native_pixels(void) { loadGraphics();return activeNative; }
bool ww_game_restart_requested(void) { return restartRequested; }
bool ww_game_title_requested(void) { return titleRequested; }
void ww_game_cancel_restart(void) { restartRequested=NO;titleRequested=NO; }
static BOOL saveGraphics(uint32_t scale,BOOL native,NSError **error) {
    NSURL *file=graphicsFile();
    if(![[NSFileManager defaultManager] createDirectoryAtURL:file.URLByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:error])return NO;
    NSDictionary *values=@{@"cloudDivisor":@(scale),@"nativePixels":@(native),@"displayMode":@(displayMode)};
    NSData *data=[NSPropertyListSerialization dataWithPropertyList:values format:NSPropertyListBinaryFormat_v1_0 options:0 error:error];
    if(!data || ![data writeToURL:file options:NSDataWritingAtomic error:error])return NO;
    cloudScale=scale;savedNative=native;
    return YES;
}
// Sound preferences are independent of System enablement and graphics settings.
static float soundLevels[7]={1,1,1,1,1,1,1};
static BOOL reflectionWet=YES;
static NSArray<NSString *> *soundKeys(void) {return @[@"ambient",@"wind",@"birds",@"crickets",@"water",@"ocean",@"depths"];}
static NSURL *soundFile(void) {return [[graphicsFile() URLByDeletingLastPathComponent] URLByAppendingPathComponent:@"sound.plist"];}
static void loadSound(void) {
    static dispatch_once_t once;
    dispatch_once(&once,^{
        NSDictionary *saved=[NSDictionary dictionaryWithContentsOfURL:soundFile()];
        id wet=saved[@"materialReflections"];
        if([wet isKindOfClass:NSNumber.class])reflectionWet=[wet boolValue];
        NSString *override=NSProcessInfo.processInfo.environment[@"WORMWOOD_AUDIO_REFLECTIONS"];
        if(override.length)reflectionWet=override.floatValue>0.;
        NSArray *keys=soundKeys();
        for(NSUInteger i=0;i<7;i++) {
            id value=saved[keys[i]];
            if([value isKindOfClass:NSNumber.class] && isfinite([value doubleValue]))soundLevels[i]=fmax(0.,fmin(1.,[value doubleValue]));
        }
    });
}
static BOOL saveSound(NSError **error) {
    NSURL *file=soundFile();
    if(![[NSFileManager defaultManager] createDirectoryAtURL:file.URLByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:error])return NO;
    NSMutableDictionary *values=[NSMutableDictionary new];NSArray *keys=soundKeys();
    for(NSUInteger i=0;i<7;i++)values[keys[i]]=@(soundLevels[i]);
    values[@"materialReflections"]=@(reflectionWet);
    NSData *data=[NSPropertyListSerialization dataWithPropertyList:values format:NSPropertyListBinaryFormat_v1_0 options:0 error:error];
    return data && [data writeToURL:file options:NSDataWritingAtomic error:error];
}
float ww_audio_reflection_gain(void) {loadSound();return reflectionWet?1.f:0.f;}
// Read on the application/control thread only; audio callbacks receive routes.
float ww_environment_sound_gain(uint32_t channel) {
    loadSound();int slot=-1;
    switch(channel){case 2:slot=1;break;case 12:case 13:case 14:case 15:slot=2;break;case 10:slot=3;break;case 8:slot=4;break;case 9:slot=5;break;case 11:slot=6;break;default:return 1.;}
    return soundLevels[0]*soundLevels[slot];
}

#import <CoreText/CoreText.h>
#import <AVFoundation/AVFoundation.h>
#include <fcntl.h>
#include <unistd.h>
#include <opus/opusfile.h>

// Decode off the main/audio threads. AVAudioPlayerNode owns the immutable PCM;
// no file IO, decoder work, allocation or locks occur in our audio callback.
@interface MirrorPauseMusic : NSObject
@property(nonatomic,strong) AVAudioEngine *engine;
@property(nonatomic,strong) AVAudioPlayerNode *player;
@property(nonatomic,strong) AVAudioPCMBuffer *buffer;
@property(nonatomic) BOOL wanted, loading;
@end
@implementation MirrorPauseMusic
-(void)setVisible:(BOOL)visible path:(NSString *)path {
    self.wanted=visible;
    if(!visible){[self.player pause];return;}
    if(self.buffer){if(self.engine && !self.engine.running)[self.engine startAndReturnError:nil];[self.player play];return;}
    if(self.loading)return;
    self.loading=YES;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY,0),^{
        int error=0;OggOpusFile *file=op_open_file(path.fileSystemRepresentation,&error);
        AVAudioPCMBuffer *buffer=nil;
        if(file){
            ogg_int64_t frames=op_pcm_total(file,-1);
            if(frames>0 && frames<48000LL*3600){
                AVAudioFormat *format=[[AVAudioFormat alloc]initStandardFormatWithSampleRate:48000 channels:2];
                buffer=[[AVAudioPCMBuffer alloc]initWithPCMFormat:format frameCapacity:(AVAudioFrameCount)frames];
                float scratch[11520];AVAudioFrameCount cursor=0;int count;
                while((count=op_read_float_stereo(file,scratch,11520))>0){
                    if(cursor+count>buffer.frameCapacity){buffer=nil;break;}
                    for(int i=0;i<count;i++){buffer.floatChannelData[0][cursor+i]=scratch[i*2];buffer.floatChannelData[1][cursor+i]=scratch[i*2+1];}
                    cursor+=count;
                }
                if(count<0)buffer=nil;else buffer.frameLength=cursor;
            }
            op_free(file);
        }
        dispatch_async(dispatch_get_main_queue(),^{
            self.loading=NO;
            if(!buffer || !buffer.frameLength){NSLog(@"Pause theme could not decode: %@",path);return;}
            self.buffer=buffer;
            @try { self.engine=[AVAudioEngine new];self.player=[AVAudioPlayerNode new];
            [self.engine attachNode:self.player];[self.engine connect:self.player to:self.engine.mainMixerNode format:buffer.format];
            self.player.volume=0.55;
            [self.player scheduleBuffer:buffer atTime:nil options:AVAudioPlayerNodeBufferLoops completionHandler:nil];
            if(self.wanted){[self.engine startAndReturnError:nil];[self.player play];}
            } @catch(NSException *exception) { self.engine=nil;self.player=nil;NSLog(@"Pause theme output unavailable: %@",exception.reason); }
        });
    });
}
@end
static MirrorPauseMusic *pauseMusic;
static NSString *pauseRoot;
void ww_pause_assets(const char *root){pauseRoot=[NSString stringWithUTF8String:root];}

enum { MirrorPauseWorkstation = 1u << 6, MirrorPauseHosting = 1u << 7, MirrorPauseEmbedded = 1u << 8 };

// Thin Cocoa surface: all page contents, hit-testing, selection and actions
// come from Platform/PauseMenu.rs. No product navigation belongs in this view.
static NSRect pauseRect(NSArray *value) {
    return value.count==4?NSMakeRect([value[0] doubleValue],[value[1] doubleValue],
        [value[2] doubleValue],[value[3] doubleValue]):NSZeroRect;
}
@interface MirrorPauseMenu : NSView
@property(nonatomic,strong) NSDictionary *framePacket;
@property(nonatomic,strong) NSMutableArray<NSDictionary *> *events;
@property(nonatomic,strong) NSImage *logo;
@property(nonatomic,strong) NSImage *titleLogo;
@property(nonatomic,strong) NSFont *font;
@property(nonatomic,strong) id monitor;
@end
@implementation MirrorPauseMenu
-(BOOL)isFlipped{return YES;}
-(BOOL)acceptsFirstResponder{return YES;}
-(BOOL)isOpaque{return NO;}
-(instancetype)initWithFrame:(NSRect)frame {
    if(!(self=[super initWithFrame:frame]))return nil;
    self.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;
    NSURL *fontURL=[NSURL fileURLWithPath:[(pauseRoot?:NSFileManager.defaultManager.currentDirectoryPath) stringByAppendingPathComponent:@"Procedures/Fonts/AlegreyaSans-Regular.ttf"]];
    CTFontManagerRegisterFontsForURL((__bridge CFURLRef)fontURL,kCTFontManagerScopeProcess,NULL);
    self.font=[NSFont fontWithName:@"AlegreyaSans-Regular" size:24]?:[NSFont systemFontOfSize:24];
    self.logo=[[NSImage alloc]initWithContentsOfFile:[(pauseRoot?:NSFileManager.defaultManager.currentDirectoryPath) stringByAppendingPathComponent:@"Procedures/Assets/PauseMenu/title_logo.png"]];
    self.titleLogo=[[NSImage alloc]initWithContentsOfFile:[(pauseRoot?:NSFileManager.defaultManager.currentDirectoryPath) stringByAppendingPathComponent:@"Procedures/Title/mirror.png"]];
    self.events=[NSMutableArray new];return self;
}
-(void)enqueue:(NSDictionary *)event {if(self.events.count<32)[self.events addObject:event];}
-(void)text:(NSString *)text rect:(NSRect)rect size:(CGFloat)size color:(NSColor *)color {
    NSMutableParagraphStyle *style=[NSMutableParagraphStyle new];style.alignment=NSTextAlignmentCenter;
    [text drawInRect:rect withAttributes:@{NSFontAttributeName:[NSFont fontWithName:self.font.fontName size:size],NSForegroundColorAttributeName:color,NSParagraphStyleAttributeName:style}];
}
-(void)drawMirrorLogo:(NSRect)target seconds:(double)time {
    if(!self.titleLogo){[self.logo drawInRect:target fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];return;}
    const int rows=72;NSSize src=self.titleLogo.size;
    for(int i=0;i<rows;i++){
        double v=(double)i/rows;
        NSRect to=NSMakeRect(target.origin.x+sin(v*18.+time*1.1)*8.,target.origin.y+target.size.height*v,target.size.width,target.size.height/rows+1.);
        NSRect from=NSMakeRect(0,src.height*(1.-v-1./rows),src.width,src.height/rows+0.5);
        [self.titleLogo drawInRect:to fromRect:from operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
    }
}
-(void)drawTitle:(NSDictionary *)packet visual:(NSDictionary *)visual {
    [[NSColor colorWithWhite:0 alpha:.16]setFill];NSRectFill(self.bounds);
    [self drawMirrorLogo:pauseRect(packet[@"logo"]) seconds:[visual[@"seconds"] doubleValue]];
    for(NSArray *points in visual[@"scope"]){
        NSBezierPath *path=[NSBezierPath bezierPath];BOOL first=YES;
        for(NSArray *p in points){NSPoint q=NSMakePoint([p[0] doubleValue],[p[1] doubleValue]);if(first){[path moveToPoint:q];first=NO;}else{[path lineToPoint:q];}}
        path.lineWidth=3.;[[NSColor colorWithSRGBRed:.10 green:1 blue:.3 alpha:.25]setStroke];[path stroke];
        path.lineWidth=1.15;[[NSColor colorWithSRGBRed:.5 green:1 blue:.64 alpha:1]setStroke];[path stroke];
    }
    [self text:packet[@"heading"]?:@"" rect:pauseRect(packet[@"title"]) size:26 color:NSColor.whiteColor];
    NSRect subtitle=pauseRect(packet[@"title"]);subtitle.origin.y+=28;subtitle.size.height=25;
    [self text:visual[@"subtitle"]?:@"" rect:subtitle size:18 color:NSColor.whiteColor];
    id entry=visual[@"entry"];
    if([entry isKindOfClass:NSString.class]){
        NSRect r=pauseRect(packet[@"clip"]);r=NSMakeRect((NSWidth(self.bounds)-500)/2,r.origin.y-48,500,36);
        [[NSColor colorWithWhite:.03 alpha:.8]setFill];NSRectFill(r);[[NSColor whiteColor]setStroke];NSFrameRect(r);
        [self text:[entry stringByAppendingString:@"▏"] rect:NSInsetRect(r,5,4) size:22 color:NSColor.whiteColor];
    }
    [NSGraphicsContext saveGraphicsState];NSRectClip(pauseRect(packet[@"clip"]));
    for(NSDictionary *row in packet[@"rows"]){
        NSRect r=pauseRect(row[@"rect"]);BOOL hot=[row[@"selected"] boolValue];
        [[NSColor colorWithSRGBRed:.70 green:.66 blue:.58 alpha:1]setFill];NSRectFill(NSOffsetRect(r,0,3));
        [[NSColor colorWithSRGBRed:hot?.98:.90 green:hot?.95:.88 blue:hot?.85:.82 alpha:1]setFill];NSRectFill(r);
        [self text:row[@"label"] rect:NSInsetRect(r,4,3) size:23 color:[NSColor colorWithWhite:.1 alpha:1]];
    }
    [NSGraphicsContext restoreGraphicsState];
}
-(void)drawRect:(NSRect)dirty {
    NSDictionary *packet=self.framePacket;if(!packet)return;
    if([packet[@"title_screen"] isKindOfClass:NSDictionary.class]){[self drawTitle:packet visual:packet[@"title_screen"]];return;}
    [[NSColor colorWithWhite:0.015 alpha:0.78]setFill];NSRectFill(self.bounds);
    [self drawMirrorLogo:pauseRect(packet[@"logo"]) seconds:[packet[@"animation_seconds"] doubleValue]];
    if([packet[@"show_prismals"] boolValue])[self text:@"prismals" rect:pauseRect(packet[@"brand"]) size:28 color:[NSColor colorWithSRGBRed:0.18 green:1 blue:0.32 alpha:1]];
    [self text:packet[@"heading"]?:@"" rect:pauseRect(packet[@"title"]) size:26 color:NSColor.whiteColor];
    [NSGraphicsContext saveGraphicsState];NSRectClip(pauseRect(packet[@"clip"]));
    for(NSDictionary *row in packet[@"rows"]){
        NSRect r=pauseRect(row[@"rect"]);BOOL hot=[row[@"selected"] boolValue],enabled=[row[@"enabled"] boolValue];
        [[NSColor colorWithSRGBRed:0.81 green:0.78 blue:0.72 alpha:1]setFill];NSRectFill(NSOffsetRect(r,0,4));
        [[NSColor colorWithSRGBRed:hot?0.96:0.90 green:hot?0.94:0.88 blue:hot?0.88:0.83 alpha:1]setFill];NSRectFill(r);
        [[NSColor colorWithWhite:1 alpha:0.6]setFill];NSRectFill(NSMakeRect(r.origin.x,r.origin.y,r.size.width,2));
        NSColor *ink=[NSColor colorWithWhite:enabled?0.12:0.45 alpha:1];
        if(row[@"control"]&&row[@"control"]!=NSNull.null){
            [self text:row[@"label"]?:@"" rect:NSMakeRect(r.origin.x+4,r.origin.y+2,r.size.width-8,r.size.height*0.52) size:21 color:ink];
            CGFloat left=r.origin.x+20,width=r.size.width-40,y=r.origin.y+r.size.height-13,value=MAX(0,MIN(1,[row[@"control"] doubleValue]));
            [[NSColor colorWithSRGBRed:.18 green:.19 blue:.18 alpha:1]setFill];NSRectFill(NSMakeRect(left,y,width,4));
            [[NSColor colorWithSRGBRed:.30 green:.78 blue:.34 alpha:1]setFill];NSRectFill(NSMakeRect(left,y,width*value,4));
            [[NSColor colorWithSRGBRed:.12 green:.13 blue:.12 alpha:1]setFill];NSRectFill(NSMakeRect(left+width*value-3,y-5,6,14));
            [[NSColor colorWithSRGBRed:.84 green:.90 blue:.82 alpha:1]setFill];NSRectFill(NSMakeRect(left+width*value-2,y-4,4,12));
        }else{[self text:row[@"label"]?:@"" rect:NSInsetRect(r,4,3) size:24 color:ink];}
    }
    [self text:packet[@"help"]?:@"" rect:pauseRect(packet[@"help_rect"]) size:22 color:NSColor.whiteColor];
    [NSGraphicsContext restoreGraphicsState];
    NSString *notice=packet[@"notice"];
    [self text:notice.length?notice:@"" rect:pauseRect(packet[@"footer"]) size:18 color:[NSColor colorWithWhite:0.85 alpha:1]];
}
-(void)mouseDown:(NSEvent *)event {
    NSPoint p=[self convertPoint:event.locationInWindow fromView:nil];
    [self enqueue:@{@"type":@"pointer",@"x":@(p.x),@"y":@(p.y)}];
}
-(void)scrollWheel:(NSEvent *)event {[self enqueue:@{@"type":@"scroll",@"delta":@(event.scrollingDeltaY)}];}
-(void)keyDown:(NSEvent *)event {
    NSString *key=nil;
    switch(event.keyCode){case 53:key=@"escape";break;case 43:key=@"comma";break;case 125:key=@"down";break;case 126:key=@"up";break;case 123:key=@"left";break;case 124:key=@"right";break;case 36:key=@"enter";break;case 49:key=@"space";break;case 51:key=@"backspace";break;case 56:key=@"left_shift";break;case 60:key=@"right_shift";break;case 59:key=@"left_ctrl";break;case 62:key=@"right_ctrl";break;case 58:key=@"left_alt";break;case 61:key=@"right_alt";break;case 55:key=@"left_super";break;case 54:key=@"right_super";break;}
    BOOL typing=self.framePacket[@"title_screen"]!=NSNull.null && [self.framePacket[@"title_screen"] isKindOfClass:NSDictionary.class];
    if((typing||[self.framePacket[@"capturing_control"] boolValue]) && !(event.modifierFlags&(NSEventModifierFlagCommand|NSEventModifierFlagControl)) && event.characters.length && event.keyCode!=36 && event.keyCode!=51 && event.keyCode!=53 && event.keyCode<123){
        [self enqueue:@{@"type":@"text",@"text":event.characters}];
    }
    if(event.keyCode==12&&(event.modifierFlags&NSEventModifierFlagCommand))key=@"quit";
    if(key)[self enqueue:WWPauseKeyPacket(key,(event.modifierFlags&(NSEventModifierFlagShift|NSEventModifierFlagControl|NSEventModifierFlagOption|NSEventModifierFlagCommand))!=0,event.isARepeat)];
}
-(void)viewWillMoveToWindow:(NSWindow *)window {
    if(self.monitor){[NSEvent removeMonitor:self.monitor];self.monitor=nil;}
    [super viewWillMoveToWindow:window];if(!window)return;
    __weak MirrorPauseMenu *weak=self;
    self.monitor=[NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown|NSEventMaskKeyUp handler:^NSEvent *(NSEvent *event){
        MirrorPauseMenu *menu=weak;if(!menu||event.window!=menu.window)return event;
        if(event.type==NSEventTypeKeyUp){[menu.window.contentView keyUp:event];return nil;}
        [menu keyDown:event];return nil;
    }];
}
-(void)dealloc{if(self.monitor)[NSEvent removeMonitor:self.monitor];}
@end
static char pauseAssociation;
bool ww_pause_present(void *nativeWindow,bool visible,const char *frame){
    if(!nativeWindow)return false;NSWindow *window=(__bridge NSWindow *)nativeWindow;
    MirrorPauseMenu *menu=objc_getAssociatedObject(window,&pauseAssociation);
    if(!pauseMusic)pauseMusic=[MirrorPauseMusic new];
    BOOL isTitle=frame && strstr(frame,"\"title_screen\":{")!=NULL;
    [pauseMusic setVisible:(visible&&!isTitle) path:[(pauseRoot?:NSFileManager.defaultManager.currentDirectoryPath) stringByAppendingPathComponent:@"Procedures/Assets/PauseMenu/room_eyes.opus"]];
    if(!visible){if(menu){[menu removeFromSuperview];objc_setAssociatedObject(window,&pauseAssociation,nil,OBJC_ASSOCIATION_RETAIN_NONATOMIC);[window makeFirstResponder:window.contentView];}return true;}
    if(!frame)return false;
    NSDictionary *packet=[NSJSONSerialization JSONObjectWithData:[[NSString stringWithUTF8String:frame] dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
    if(![packet isKindOfClass:NSDictionary.class])return false;
    if(!menu){menu=[[MirrorPauseMenu alloc]initWithFrame:window.contentView.bounds];objc_setAssociatedObject(window,&pauseAssociation,menu,OBJC_ASSOCIATION_RETAIN_NONATOMIC);[window.contentView addSubview:menu positioned:NSWindowAbove relativeTo:nil];[window makeFirstResponder:menu];}
    if(![menu.framePacket isEqual:packet]){menu.framePacket=packet;menu.needsDisplay=YES;}
    return true;
}
static size_t pauseCopyJson(id value,uint8_t *out,size_t capacity){
    NSData *bytes=[NSJSONSerialization dataWithJSONObject:value options:0 error:nil];
    if(!bytes||bytes.length>capacity)return SIZE_MAX;
    memcpy(out,bytes.bytes,bytes.length);return bytes.length;
}
size_t ww_pause_events(void *nativeWindow,uint8_t *out,size_t capacity){
    if(!nativeWindow)return 0;MirrorPauseMenu *menu=objc_getAssociatedObject((__bridge NSWindow *)nativeWindow,&pauseAssociation);
    if(!menu)return 0;size_t n=pauseCopyJson(menu.events,out,capacity);if(n!=SIZE_MAX)[menu.events removeAllObjects];return n;
}
size_t ww_pause_environment(uint8_t *out,size_t capacity){
    loadGraphics();loadSound();NSMutableArray *levels=[NSMutableArray new];for(int i=0;i<7;i++)[levels addObject:@(soundLevels[i])];
    return pauseCopyJson(@{@"game_world":@YES,@"super_key":@YES,@"graphics":@YES,@"sound":@YES,@"hosting":@YES,@"remote_pairing":@YES,@"title_return":WWPauseTitleReturn(NSProcessInfo.processInfo.arguments),@"display_mode":@(displayMode),@"cloud_scale":@(cloudScale),@"native_pixels":@(savedNative),@"active_native_pixels":@(activeNative),@"sound_levels":levels,@"reflection_wet":@(reflectionWet)},out,capacity);
}
bool ww_pause_service(uint32_t action,double fraction){
    NSError *error=nil;
    switch(action){
        case 20:displayMode=(displayMode+1)%3;saveGraphics(cloudScale,savedNative,&error);break;
        case 21:cloudScale=cloudScale==1?2:cloudScale==2?4:1;saveGraphics(cloudScale,savedNative,&error);break;
        case 22:saveGraphics(cloudScale,!savedNative,&error);break;
        case 23:restartRequested=YES;break;
        case 51:restartRequested=YES;titleRequested=YES;break;
        case 37:reflectionWet=!reflectionWet;saveSound(&error);break;
        case 38:for(int i=0;i<7;i++)soundLevels[i]=1;saveSound(&error);break;
        case 50:atomic_store(&remotePairRequested,true);break;
        default:if(action<30||action>=37)return false;soundLevels[action-30]=fmax(0,fmin(1,fraction));saveSound(&error);break;
    }
    if(error){NSLog(@"Pause settings: %@",error);return false;}return true;
}

// The pairing controls serve both the optional Sleep screen and the live DAW.
static NSURL *hostLocalWebDAWURL(NSString *pairing, BOOL preview) {
    NSString *prefix=@"http://127.0.0.1:18749/#";
    if(![pairing hasPrefix:prefix]||pairing.length!=prefix.length+48)return nil;
    NSString *token=[pairing substringFromIndex:prefix.length];
    NSCharacterSet *hex=[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"];
    if([token rangeOfCharacterFromSet:hex.invertedSet].location!=NSNotFound)return nil;
    // The fragment stays in the browser and out of HTTP requests to the site.
    NSString *base=preview?@"http://127.0.0.1:8770/?local-preview=1&plugin-queue=1#local-host=":@"https://mirror.prismals.net/#local-host=";
    return [NSURL URLWithString:[NSString stringWithFormat:@"%@%@%@",base,token,preview?@"&resume=1":@""]];
}

static CGFloat hostHeadingY(NSRect bounds) {
    CGFloat height=bounds.size.height;
    CGFloat controlsBottom=bounds.size.width<500?392:354;
    return MIN(height*0.38,MAX(12,height-controlsBottom));
}

@interface MirrorProjectPairingCodeView : NSView
- (instancetype)initWithFrame:(NSRect)frame pairingLink:(NSString *)link;
@end

@implementation MirrorProjectPairingCodeView {
    NSBitmapImageRep *_modules;
}
- (instancetype)initWithFrame:(NSRect)frame pairingLink:(NSString *)link {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    CIFilter *filter = [CIFilter filterWithName:@"CIQRCodeGenerator"];
    [filter setValue:[link dataUsingEncoding:NSUTF8StringEncoding] forKey:@"inputMessage"];
    CIImage *image = filter.outputImage;
    if (!image || CGRectIsEmpty(image.extent)) return nil;
    CGImageRef modules = [[CIContext context] createCGImage:image fromRect:image.extent];
    if (!modules) return nil;
    _modules = [[NSBitmapImageRep alloc] initWithCGImage:modules];
    CGImageRelease(modules);
    [self setAccessibilityElement:YES];
    [self setAccessibilityRole:NSAccessibilityImageRole];
    [self setAccessibilityLabel:@"Mirror project sync pairing code"];
    return self;
}
- (BOOL)isOpaque { return YES; }
- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.whiteColor setFill];
    NSRectFill(dirtyRect);
    NSRect pixels = NSIntegralRectWithOptions([self convertRectToBacking:self.bounds], NSAlignAllEdgesInward);
    const NSInteger quietZone = 4;
    const NSInteger modules = _modules.pixelsWide;
    const CGFloat pixelsPerModule = floor(MIN(NSWidth(pixels), NSHeight(pixels)) / (modules + 2 * quietZone));
    if (pixelsPerModule < 1) return;
    const CGFloat side = modules * pixelsPerModule;
    NSRect code = NSMakeRect(floor(NSMidX(pixels) - side / 2), floor(NSMidY(pixels) - side / 2), side, side);
    CGContextRef context = NSGraphicsContext.currentContext.CGContext;
    CGContextSaveGState(context);
    CGContextSetInterpolationQuality(context, kCGInterpolationNone);
    CGContextSetShouldAntialias(context, false);
    CGContextDrawImage(context, [self convertRectFromBacking:code], _modules.CGImage);
    CGContextRestoreGState(context);
}
@end

@interface MirrorHostView : NSView
@property(nonatomic) BOOL finished;
@property(nonatomic,readonly) BOOL foregroundHosting;
@property(nonatomic,copy) NSString *pairingURL;
@property(nonatomic,strong) NSURL *localWebDAWURL;
// 0 local-only, 1 connecting, 2 encrypted link ready, 3 relay disconnected.
@property(nonatomic) uint32_t remoteState;
@property(nonatomic) uint32_t remoteAction;
@property(nonatomic,strong) NSButton *localButton;
@property(nonatomic,strong) NSButton *relayButton;
@property(nonatomic,strong) NSButton *pairingButton;
@property(nonatomic,strong) NSButton *phoneButton;
@property(nonatomic,strong) NSButton *stopButton;
@property(nonatomic,copy) NSString *loopbackURL,*phoneLink;
@property(nonatomic,copy) NSString *phonePairingError;
@property(nonatomic,strong) WWLocalProjectHost *phoneHost;
@property(nonatomic,strong) NSWindow *phonePairingWindow;
@property(atomic,copy) NSArray<NSString *> *phonePairingResult;
-(instancetype)initWithFrame:(NSRect)frame foregroundHosting:(BOOL)foregroundHosting;
-(void)showPhonePairingErrorIfVisible;
@end
@implementation MirrorHostView
-(BOOL)isFlipped{return YES;}
-(BOOL)acceptsFirstResponder{return YES;}
-(instancetype)initWithFrame:(NSRect)frame {
    return [self initWithFrame:frame foregroundHosting:NO];
}
-(instancetype)initWithFrame:(NSRect)frame foregroundHosting:(BOOL)foregroundHosting {
    self=[super initWithFrame:frame];if(!self)return nil;
    _foregroundHosting=foregroundHosting;
    self.localButton=[NSButton buttonWithTitle:@"Open Web DAW on This Mac" target:self action:@selector(openLocalWebDAW:)];
    self.localButton.enabled=NO;
    self.relayButton=[NSButton buttonWithTitle:@"Enable internet sync" target:self action:@selector(toggleRelay:)];
    self.pairingButton=[NSButton buttonWithTitle:@"Copy pairing link" target:self action:@selector(copyPairing:)];
    self.phoneButton=[NSButton buttonWithTitle:@"Pair iPhone" target:self action:@selector(pairPhone:)];
    [self addSubview:self.localButton];[self addSubview:self.relayButton];[self addSubview:self.pairingButton];
    [self addSubview:self.phoneButton];
    if(foregroundHosting){
        self.stopButton=[NSButton buttonWithTitle:@"Stop Hosting" target:self action:@selector(stopHosting:)];
        [self addSubview:self.stopButton];
    }
    [self layout];return self;
}
-(void)layout {
    [super layout];CGFloat w=self.bounds.size.width;
    if(self.foregroundHosting){
        CGFloat width=(w-60)/2;
        self.localButton.frame=NSMakeRect(24,78,width,34);
        self.phoneButton.frame=NSMakeRect(w-24-width,78,width,34);
        self.relayButton.frame=NSMakeRect(24,122,width,34);
        self.pairingButton.frame=NSMakeRect(w-24-width,122,width,34);
        self.stopButton.frame=NSMakeRect((w-200)/2,204,200,34);
        return;
    }
    CGFloat y=hostHeadingY(self.bounds);
    CGFloat localWidth=MIN(250,MAX(0,w-24));
    self.localButton.frame=NSMakeRect((w-localWidth)/2,y+230,localWidth,34);
    self.phoneButton.frame=NSMakeRect((w-localWidth)/2,y+(w<500?350:310),localWidth,34);
    if(w<500){
        CGFloat relayWidth=MIN(220,localWidth),pairingWidth=MIN(200,localWidth);
        self.relayButton.frame=NSMakeRect((w-relayWidth)/2,y+270,relayWidth,34);
        self.pairingButton.frame=NSMakeRect((w-pairingWidth)/2,y+310,pairingWidth,34);
    }else{
        self.relayButton.frame=NSMakeRect(w/2-226,y+270,220,34);
        self.pairingButton.frame=NSMakeRect(w/2+6,y+270,220,34);
    }
}
-(void)resizeSubviewsWithOldSize:(NSSize)oldSize {[super resizeSubviewsWithOldSize:oldSize];[self setNeedsLayout:YES];}
-(void)setRemoteState:(uint32_t)state {
    _remoteState=state;
    self.relayButton.title=(state==1||state==2)?@"Disable internet sync":(state==3?@"Retry internet sync":@"Enable internet sync");
    [self setNeedsDisplay:YES];
}
-(void)setLocalPairing:(NSString *)url {
    self.pairingURL=url;
    self.loopbackURL=url;
    BOOL preview=[NSProcessInfo.processInfo.environment[@"MIRROR_WEB_DAW_PREVIEW"] isEqualToString:@"1"];
    self.localWebDAWURL=hostLocalWebDAWURL(url,preview);
    self.localButton.enabled=self.localWebDAWURL!=nil;
}
-(void)openLocalWebDAW:(id)sender {
    if(self.localWebDAWURL)[NSWorkspace.sharedWorkspace openURL:self.localWebDAWURL];
}
-(void)toggleRelay:(id)sender {if(self.remoteAction!=2)self.remoteAction=1;}
-(void)stopHosting:(id)sender {self.remoteAction=2;}
-(void)copyPairing:(id)sender {
    if(self.pairingURL.length){[NSPasteboard.generalPasteboard clearContents];[NSPasteboard.generalPasteboard setString:self.pairingURL forType:NSPasteboardTypeString];}
}
-(void)copyPhoneLink:(id)sender {
    [NSPasteboard.generalPasteboard clearContents];
    [NSPasteboard.generalPasteboard setString:self.phoneLink forType:NSPasteboardTypeString];
}
-(void)showPhoneLink {
    [self copyPhoneLink:nil];
    if(!self.phonePairingWindow){
        self.phonePairingWindow=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,380,445)
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
        self.phonePairingWindow.releasedWhenClosed=NO;
        self.phonePairingWindow.title=@"Pair iPhone";
        if(self.foregroundHosting)self.phonePairingWindow.collectionBehavior=NSWindowCollectionBehaviorFullScreenAuxiliary;
        MirrorProjectPairingCodeView *code = [[MirrorProjectPairingCodeView alloc]
            initWithFrame:NSMakeRect(20,105,340,320) pairingLink:self.phoneLink];
        if (code) [self.phonePairingWindow.contentView addSubview:code];
        NSString *instructions = code ?
            @"In the Mirror app on your iPhone, open Pause → Project sync → Scan pairing code. Both devices must be on the same Wi-Fi." :
            @"The QR code could not be displayed. Copy the link and use Pause → Project sync → Enter pairing link in Mirror on your iPhone.";
        NSTextField *label=[NSTextField wrappingLabelWithString:instructions];
        label.frame=NSMakeRect(24,48,332,50);
        [self.phonePairingWindow.contentView addSubview:label];
        NSButton *copy = [NSButton buttonWithTitle:@"Copy pairing link" target:self action:@selector(copyPhoneLink:)];
        copy.frame = NSMakeRect(105,12,170,29);
        [self.phonePairingWindow.contentView addSubview:copy];
        [self.phonePairingWindow center];
    }
    [self.phonePairingWindow makeKeyAndOrderFront:nil];
}
-(void)pairPhone:(id)sender {
    if(self.phoneLink){[self showPhoneLink];return;}
    self.phoneButton.enabled=NO;
    self.phoneButton.title=@"Preparing iPhone pairing…";
    __weak MirrorHostView *view=self;
    self.phoneHost=[[WWLocalProjectHost alloc] initWithLoopbackLink:self.loopbackURL ready:^(NSString *link, NSString *error){
        view.phonePairingResult=@[link?:@"",error?:@""];
    }];
}
-(void)updatePhonePairing {
    NSArray<NSString *> *result=self.phonePairingResult;
    if(!result)return;
    self.phonePairingResult=nil;
    self.phoneButton.enabled=YES;
    self.phoneButton.title=@"Pair iPhone";
    if(result.firstObject.length){
        self.phoneLink=result.firstObject;
        if(!self.foregroundHosting||self.window.visible)[self showPhoneLink];
    }
    else{
        [self.phoneHost stop];self.phoneHost=nil;
        self.phonePairingError=result.lastObject;
        [self showPhonePairingErrorIfVisible];
    }
}
-(void)showPhonePairingErrorIfVisible {
    if(!self.phonePairingError.length||!self.window.visible)return;
    NSAlert *alert=[NSAlert new];alert.messageText=@"iPhone pairing unavailable";alert.informativeText=self.phonePairingError;
    self.phonePairingError=nil;
    [alert beginSheetModalForWindow:self.window completionHandler:nil];
}
-(void)stopPhonePairing{
    [self.phonePairingWindow close];self.phonePairingWindow=nil;
    [self.phoneHost stop];self.phoneHost=nil;self.phoneLink=nil;
}
-(void)drawRect:(NSRect)dirty {
    [[NSColor blackColor]setFill];NSRectFill(self.bounds);
    NSMutableParagraphStyle *paragraph=[NSMutableParagraphStyle new];paragraph.alignment=NSTextAlignmentCenter;
    CGFloat w=self.bounds.size.width;
    NSString *status=self.foregroundHosting?@"Mirror is hosting. You can keep using the workstation.":@"Local session sync is ready on this Mac.";
    if(self.remoteState==1)status=@"Connecting encrypted internet sync… Local sync stays available.";
    if(self.remoteState==2)status=@"Encrypted internet sync is ready. Copy the pairing link to your web DAW.";
    if(self.remoteState==3)status=@"Internet sync disconnected. Local sync stays available; you can retry below.";
    NSDictionary *statusStyle=@{NSFontAttributeName:[NSFont systemFontOfSize:15],NSForegroundColorAttributeName:NSColor.lightGrayColor,NSParagraphStyleAttributeName:paragraph};
    NSDictionary *noteStyle=@{NSFontAttributeName:[NSFont systemFontOfSize:12],NSForegroundColorAttributeName:NSColor.grayColor,NSParagraphStyleAttributeName:paragraph};
    if(self.foregroundHosting){
        [status drawInRect:NSMakeRect(24,24,w-48,46) withAttributes:statusStyle];
        [@"Internet sync requires a Mirror account." drawInRect:NSMakeRect(24,168,w-48,23) withAttributes:noteStyle];
        return;
    }
    CGFloat y=hostHeadingY(self.bounds);
    [@"Mirror is now hosting." drawInRect:NSMakeRect(24,y,w-48,60) withAttributes:@{NSFontAttributeName:[NSFont systemFontOfSize:32 weight:NSFontWeightMedium],NSForegroundColorAttributeName:NSColor.whiteColor,NSParagraphStyleAttributeName:paragraph}];
    [@"Click here to return to the game." drawInRect:NSMakeRect(24,y+64,w-48,48) withAttributes:@{NSFontAttributeName:[NSFont systemFontOfSize:19],NSForegroundColorAttributeName:NSColor.lightGrayColor,NSParagraphStyleAttributeName:paragraph}];
    [status drawInRect:NSMakeRect(24,y+136,w-48,52) withAttributes:statusStyle];
    [@"Internet sync preview requires your Mirror account. C copies the link. R toggles internet sync." drawInRect:NSMakeRect(24,y+190,w-48,40) withAttributes:noteStyle];
}
-(void)mouseDown:(NSEvent *)event{if(!self.foregroundHosting)self.finished=YES;}
-(void)keyDown:(NSEvent *)event {
    if(event.isARepeat)return;
    if(event.keyCode==8){[self copyPairing:nil];return;}
    if(event.keyCode==15){[self toggleRelay:nil];return;}
    if(self.foregroundHosting){
        if(event.keyCode==53)[self.window orderOut:nil];else[super keyDown:event];
    }else if(event.keyCode==53||event.keyCode==36||event.keyCode==49)self.finished=YES;
}
@end
@interface MirrorHostWindow : NSWindow @end
@implementation MirrorHostWindow
-(BOOL)canBecomeKeyWindow{return YES;}
@end
static MirrorHostWindow *hostWindow;
static NSWindow *hostPreviousWindow;
static MirrorHostView *hostView;
void ww_host_screen_begin(const char *url){
    [NSApplication sharedApplication];
    hostPreviousWindow=NSApp.keyWindow?:NSApp.mainWindow;
    if(!hostPreviousWindow)for(NSWindow *window in NSApp.windows)if(window.visible){hostPreviousWindow=window;break;}
    if(pauseMusic)[pauseMusic setVisible:NO path:@""];
    NSRect frame=hostPreviousWindow?hostPreviousWindow.frame:NSMakeRect(0,0,1000,700);
    hostWindow=[[MirrorHostWindow alloc]initWithContentRect:frame styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    hostWindow.releasedWhenClosed=NO;hostWindow.title=@"Mirror — Hosting";hostWindow.backgroundColor=NSColor.blackColor;
    hostWindow.appearance=[NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    hostView=[[MirrorHostView alloc]initWithFrame:NSMakeRect(0,0,frame.size.width,frame.size.height)];
    hostView.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;[hostView setLocalPairing:[NSString stringWithUTF8String:url]];
    hostWindow.contentView=hostView;[hostWindow makeKeyAndOrderFront:nil];[hostWindow makeFirstResponder:hostView];
    [hostPreviousWindow orderOut:nil];[hostWindow displayIfNeeded];
}
bool ww_host_screen_poll(void){
    @autoreleasepool {
        // Bounded draining leaves time for queued session requests.
        for(int i=0;i<32;i++){
            NSEvent *event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:NSDate.distantPast inMode:NSDefaultRunLoopMode dequeue:YES];
            if(!event)break;
            // A hidden game window must not consume the return/copy shortcuts.
            if(event.type==NSEventTypeKeyDown&&event.window==hostWindow)[hostView keyDown:event];else [NSApp sendEvent:event];
        }
        [hostView updatePhonePairing];
        [NSApp updateWindows];
        return !hostWindow.visible||hostView.finished;
    }
}
void ww_host_screen_end(void){
    [hostView stopPhonePairing];
    [hostWindow orderOut:nil];hostWindow=nil;hostView=nil;
    [hostPreviousWindow makeKeyAndOrderFront:nil];hostPreviousWindow=nil;
}
uint32_t ww_host_screen_action(void){uint32_t action=hostView.remoteAction;hostView.remoteAction=0;return action;}
void ww_host_screen_state(uint32_t state){hostView.remoteState=state;}
void ww_host_screen_link(const char *url){hostView.pairingURL=[NSString stringWithUTF8String:url];hostView.remoteState=2;}
void ww_host_screen_local(const char *url){[hostView setLocalPairing:[NSString stringWithUTF8String:url]];hostView.remoteState=0;}

@interface MirrorLiveHostPanel : NSPanel @end
@implementation MirrorLiveHostPanel
-(void)cancelOperation:(id)sender{[self orderOut:sender];}
@end

static MirrorLiveHostPanel *liveHostWindow;
static MirrorHostView *liveHostView;

void ww_live_host_show(const char *url){
    if(!liveHostWindow){
        const NSRect frame=NSMakeRect(0,0,520,260);
        liveHostWindow=[[MirrorLiveHostPanel alloc]initWithContentRect:frame
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
        liveHostWindow.releasedWhenClosed=NO;
        liveHostWindow.collectionBehavior=NSWindowCollectionBehaviorFullScreenAuxiliary;
        liveHostWindow.title=@"Mirror — Hosting";
        liveHostWindow.appearance=[NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        liveHostView=[[MirrorHostView alloc]initWithFrame:frame foregroundHosting:YES];
        [liveHostView setLocalPairing:[NSString stringWithUTF8String:url]];
        liveHostWindow.contentView=liveHostView;
        [liveHostWindow center];
    }
    [liveHostWindow makeKeyAndOrderFront:nil];
    [liveHostWindow makeFirstResponder:liveHostView];
    [liveHostView showPhonePairingErrorIfVisible];
}

void ww_live_host_end(void){
    [liveHostView stopPhonePairing];
    [liveHostWindow close];
    liveHostWindow=nil;liveHostView=nil;
}

uint32_t ww_live_host_action(void){
    uint32_t action=liveHostView.remoteAction;
    liveHostView.remoteAction=0;
    if(action!=2)[liveHostView updatePhonePairing];
    return action;
}

void ww_live_host_state(uint32_t state){liveHostView.remoteState=state;}
void ww_live_host_link(const char *url){liveHostView.pairingURL=[NSString stringWithUTF8String:url];liveHostView.remoteState=2;}
void ww_live_host_local(const char *url){[liveHostView setLocalPairing:[NSString stringWithUTF8String:url]];liveHostView.remoteState=0;}
