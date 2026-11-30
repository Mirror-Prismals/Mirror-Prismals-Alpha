#import <Cocoa/Cocoa.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreVideo/CoreVideo.h>
#include <stdlib.h>
#include <string.h>
char *ww_background_pick_video(void) {
 __block char *path=NULL;
 void (^pick)(void)=^{NSOpenPanel *panel=[NSOpenPanel openPanel];panel.canChooseDirectories=NO;panel.allowsMultipleSelection=NO;panel.allowedFileTypes=@[@"mov",@"mp4",@"m4v",@"avi"];if([panel runModal]==NSModalResponseOK)path=strdup(panel.URL.path.UTF8String);};
 if([NSThread isMainThread])pick();else dispatch_sync(dispatch_get_main_queue(),pick);return path;
}
@interface WWBackgroundVideo:NSObject
@property AVAsset *asset;
@property AVAssetReader *reader;
@property AVAssetReaderOutput *output;
@end
@implementation WWBackgroundVideo
@end
static BOOL ww_video_restart(WWBackgroundVideo *v) {
 NSError *error=nil;v.reader=[[AVAssetReader alloc]initWithAsset:v.asset error:&error];
 AVAssetTrack *track=[[v.asset tracksWithMediaType:AVMediaTypeVideo]firstObject];if(!track||!v.reader)return NO;
 AVAssetReaderVideoCompositionOutput *output=[[AVAssetReaderVideoCompositionOutput alloc]initWithVideoTracks:@[track] videoSettings:@{(NSString*)kCVPixelBufferPixelFormatTypeKey:@(kCVPixelFormatType_32BGRA)}];output.videoComposition=[AVVideoComposition videoCompositionWithPropertiesOfAsset:v.asset];output.alwaysCopiesSampleData=NO;v.output=output;
 if(![v.reader canAddOutput:v.output])return NO;[v.reader addOutput:v.output];return [v.reader startReading];
}
void *ww_background_video_open(const char *path) {@autoreleasepool{WWBackgroundVideo *v=[WWBackgroundVideo new];v.asset=[AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:[NSString stringWithUTF8String:path]]options:nil];if(!ww_video_restart(v))return NULL;return (__bridge_retained void*)v;}}
int ww_background_video_read(void *handle,uint32_t *pixels,double *seconds) {@autoreleasepool{
 WWBackgroundVideo *v=(__bridge WWBackgroundVideo*)handle;CMSampleBufferRef sample=[v.output copyNextSampleBuffer];
 if(!sample){if(!ww_video_restart(v))return 0;sample=[v.output copyNextSampleBuffer];if(!sample)return 0;}
 *seconds=CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample));CVPixelBufferRef buffer=CMSampleBufferGetImageBuffer(sample);if(!buffer){CFRelease(sample);return 0;}
 CVPixelBufferLockBaseAddress(buffer,kCVPixelBufferLock_ReadOnly);const uint8_t *base=CVPixelBufferGetBaseAddress(buffer);size_t w=CVPixelBufferGetWidth(buffer),h=CVPixelBufferGetHeight(buffer),stride=CVPixelBufferGetBytesPerRow(buffer);
 for(size_t y=0;y<288;y++)for(size_t x=0;x<512;x++){const uint8_t *p=base+(y*h/288)*stride+(x*w/512)*4;pixels[y*512+x]=(uint32_t)p[2]|((uint32_t)p[1]<<8)|((uint32_t)p[0]<<16)|0xff000000;}
 CVPixelBufferUnlockBaseAddress(buffer,kCVPixelBufferLock_ReadOnly);CFRelease(sample);return 1;
}}
void ww_background_video_close(void *handle){if(handle){WWBackgroundVideo *v=(__bridge_transfer WWBackgroundVideo*)handle;[v.reader cancelReading];}}
char *ww_background_pick_audio(void) {
 __block char *path=NULL;void (^pick)(void)=^{NSOpenPanel *p=[NSOpenPanel openPanel];p.canChooseDirectories=NO;p.allowsMultipleSelection=NO;p.allowedFileTypes=@[@"wav",@"aiff",@"aif",@"flac",@"mp3",@"m4a",@"ogg"];if([p runModal]==NSModalResponseOK)path=strdup(p.URL.path.UTF8String);};if([NSThread isMainThread])pick();else dispatch_sync(dispatch_get_main_queue(),pick);return path;
}

static NSMutableArray *wwShaderWindows;
static NSString *wwShaderChanged;
static NSString *wwSoundChanged;
@interface WWShaderWindow : NSObject <NSWindowDelegate>
@property NSWindow *window;
@property NSTextView *editor;
@property NSTextField *status;
@property NSString *path;
@property BOOL sound;
@property NSInteger parameterKind;
@property NSButton *enabled;
@property NSSlider *sky;
@property NSSlider *hills;
@end
@implementation WWShaderWindow
-(void)save:(id)sender {NSError *error=nil;if([self.editor.string writeToFile:self.path atomically:YES encoding:NSUTF8StringEncoding error:&error]){if(self.sound){self.status.stringValue=@"Saved. Use Preview sound in onboarding to hear it.";wwSoundChanged=self.path;}else{self.status.stringValue=@"Saved. Compiling your shader…";wwShaderChanged=self.path;}}else self.status.stringValue=error.localizedDescription;}
-(void)parameter:(id)sender {NSArray *values=self.parameterKind==2?@[@(self.sky.doubleValue),@0,@0]:@[@(self.enabled.state==NSControlStateValueOn),@(self.sky.doubleValue),@(self.hills.doubleValue)];NSString *path=[[self.path stringByDeletingPathExtension]stringByAppendingString:@".params.json"];NSData *data=[NSJSONSerialization dataWithJSONObject:values options:0 error:nil];if([data writeToFile:path atomically:YES]){wwShaderChanged=path;self.status.stringValue=@"Parameters saved — live preview updated.";}}
-(void)windowWillClose:(NSNotification*)notification {[wwShaderWindows removeObject:self];}
@end
void ww_background_edit_shader(const char *path,int hasParameters){NSString *file=[NSString stringWithUTF8String:path];dispatch_async(dispatch_get_main_queue(),^{
 if(!wwShaderWindows)wwShaderWindows=[NSMutableArray new];for(WWShaderWindow *open in wwShaderWindows)if([open.path isEqual:file]){[open.window makeKeyAndOrderFront:nil];return;}
 WWShaderWindow *controller=[WWShaderWindow new];controller.path=file;controller.sound=hasParameters<0;controller.parameterKind=hasParameters;
 NSWindow *window=[[NSWindow alloc]initWithContentRect:NSMakeRect(180,160,820,640) styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];controller.window=window;window.delegate=controller;window.title=[(controller.sound?@"Workstation sound — ":@"Background — ") stringByAppendingString:file.lastPathComponent];window.releasedWhenClosed=NO;
 NSView *view=window.contentView;
 NSScrollView *scroll=[[NSScrollView alloc]initWithFrame:NSMakeRect(16,66,788,hasParameters>0?448:550)];scroll.hasVerticalScroller=YES;scroll.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;
 NSTextView *editor=[[NSTextView alloc]initWithFrame:scroll.bounds];editor.font=[NSFont monospacedSystemFontOfSize:13 weight:NSFontWeightRegular];editor.richText=NO;editor.automaticQuoteSubstitutionEnabled=NO;editor.automaticDashSubstitutionEnabled=NO;editor.automaticTextReplacementEnabled=NO;editor.string=[NSString stringWithContentsOfFile:file encoding:NSUTF8StringEncoding error:nil]?:@"";editor.verticallyResizable=YES;editor.horizontallyResizable=NO;editor.textContainer.containerSize=NSMakeSize(scroll.contentSize.width,CGFLOAT_MAX);editor.textContainer.widthTracksTextView=YES;scroll.documentView=editor;controller.editor=editor;[view addSubview:scroll];
 NSButton *save=[NSButton buttonWithTitle:controller.sound?@"Save sound":@"Save & compile" target:controller action:@selector(save:)];save.frame=NSMakeRect(16,16,150,32);save.bezelStyle=NSBezelStyleRounded;[view addSubview:save];
 NSTextField *status=[NSTextField labelWithString:controller.sound?@"Edit this sound, save, then preview it in onboarding.":@"Edit the source directly. Save & compile keeps the previous shader if an edit is invalid."];status.frame=NSMakeRect(178,18,625,30);controller.status=status;[view addSubview:status];
 if(hasParameters>0){NSString *p=[[file stringByDeletingPathExtension]stringByAppendingString:@".params.json"];NSArray *values=[NSJSONSerialization JSONObjectWithData:[NSData dataWithContentsOfFile:p]?:[NSData data] options:0 error:nil];
 if(![values isKindOfClass:NSArray.class])values=@[];
 if(hasParameters==2){
 NSTextField *label=[NSTextField labelWithString:@"Hue"];label.frame=NSMakeRect(16,584,170,28);[view addSubview:label];
 NSSlider *slider=[NSSlider sliderWithValue:values.count?[values[0]doubleValue]:0 minValue:0 maxValue:1 target:controller action:@selector(parameter:)];slider.frame=NSMakeRect(200,584,590,28);slider.continuous=YES;controller.sky=slider;[view addSubview:slider];
 }else{
 NSButton *toggle=[NSButton checkboxWithTitle:@"Show pinwheel" target:controller action:@selector(parameter:)];toggle.frame=NSMakeRect(16,584,170,30);toggle.state=values.count>0&&![values[0]boolValue]?NSControlStateValueOff:NSControlStateValueOn;controller.enabled=toggle;[view addSubview:toggle];
 for(int i=0;i<2;i++){NSTextField *label=[NSTextField labelWithString:i?@"Hills hue":@"Sky hue"];label.frame=NSMakeRect(200,584-i*36,90,28);[view addSubview:label];NSSlider *slider=[NSSlider sliderWithValue:values.count>i+1?[values[i+1]doubleValue]:0 minValue:0 maxValue:1 target:controller action:@selector(parameter:)];slider.frame=NSMakeRect(300,584-i*36,490,28);slider.continuous=YES;[view addSubview:slider];if(i)controller.hills=slider;else controller.sky=slider;}
 }
 }
 [wwShaderWindows addObject:controller];[window makeKeyAndOrderFront:nil];
 });}
char *ww_background_editor_poll(void){__block char *result=NULL;void(^poll)(void)=^{if(wwShaderChanged){result=strdup(wwShaderChanged.UTF8String);wwShaderChanged=nil;}};if([NSThread isMainThread])poll();else dispatch_sync(dispatch_get_main_queue(),poll);return result;}
void ww_background_editor_status(const char *path,const char *message){NSString *file=[NSString stringWithUTF8String:path],*text=[NSString stringWithUTF8String:message];dispatch_async(dispatch_get_main_queue(),^{for(WWShaderWindow *editor in wwShaderWindows)if([editor.path isEqual:file])editor.status.stringValue=text;});}

char *ww_sound_editor_poll(void){__block char *result=NULL;void(^poll)(void)=^{if(wwSoundChanged){result=strdup(wwSoundChanged.UTF8String);wwSoundChanged=nil;}};if([NSThread isMainThread])poll();else dispatch_sync(dispatch_get_main_queue(),poll);return result;}
