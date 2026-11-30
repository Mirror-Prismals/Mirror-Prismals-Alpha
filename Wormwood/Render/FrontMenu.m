// Launcher dialogs only. The game title screen is rendered by the game itself.
// Layout and hit testing are in logical points. Only input, exposure and layout
// changes upload a new frame.
#import "../BuildSupport/macOS/MenuRenderer.h"
#import <QuartzCore/CAMetalLayer.h>
#import <CoreText/CoreText.h>
#import <OpenGL/gl.h>
#include <limits.h>

static NSString *menuString(const char *s) { return s ? [NSString stringWithUTF8String:s] : @""; }

@interface MirrorFrontMenu : NSView <NSWindowDelegate>
@property(nonatomic,strong) CAMetalLayer *surface;
@property(nonatomic,strong) id<MTLCommandQueue> queue;
@property(nonatomic,strong) NSOpenGLContext *gl;
@property(nonatomic,strong) NSImage *logo, *studio;
@property(nonatomic,strong) NSArray<NSString *> *labels;
@property(nonatomic,copy) NSString *heading, *subtitle;
@property(nonatomic,strong) NSMutableString *entry;
@property(nonatomic) NSUInteger capacity;
@property(nonatomic) NSInteger selection, first, result;
@property(nonatomic) BOOL dirty, closing;
@end

@implementation MirrorFrontMenu
-(BOOL)acceptsFirstResponder { return YES; }
-(BOOL)isOpaque { return YES; }
-(void)drawRect:(NSRect)rect { self.dirty = YES; }
-(void)viewDidChangeBackingProperties { [super viewDidChangeBackingProperties]; self.dirty = YES; }
-(void)windowDidResize:(NSNotification *)note { self.dirty = YES; [self.gl update]; }
-(void)windowDidExpose:(NSNotification *)note { self.dirty = YES; }
-(BOOL)windowShouldClose:(NSWindow *)window { self.closing = YES; self.result = -1; return NO; }

-(BOOL)configure:(NSString *)renderer {
    if ([renderer isEqual:@"Metal"]) {
        self.surface = [CAMetalLayer layer];
        self.surface.device = MTLCreateSystemDefaultDevice();
        self.queue = [self.surface.device newCommandQueue];
        if (!self.queue) return NO;
        self.surface.pixelFormat = MTLPixelFormatBGRA8Unorm;
        self.surface.framebufferOnly = NO;
        self.surface.opaque = YES;
        self.wantsLayer = YES;
        self.layer = self.surface;
    } else {
        NSOpenGLPixelFormat *format = mirrorGLFormat();
        self.gl = format ? [[NSOpenGLContext alloc] initWithFormat:format shareContext:nil] : nil;
        if (!self.gl) return NO;
        self.wantsBestResolutionOpenGLSurface = YES;
        [self.gl setView:self];
    }
    NSString *root = NSProcessInfo.processInfo.environment[@"WORMWOOD_ASSET_ROOT"] ?: NSFileManager.defaultManager.currentDirectoryPath;
    self.logo = [[NSImage alloc] initWithContentsOfFile:[root stringByAppendingPathComponent:@"Procedures/Assets/PauseMenu/title_logo.png"]];
    self.studio = [[NSImage alloc] initWithContentsOfFile:[root stringByAppendingPathComponent:@"Art/AudioWorkstation/StudioBackdrop/studio.png"]];
    NSURL *font = [NSURL fileURLWithPath:[root stringByAppendingPathComponent:@"Procedures/Fonts/AlegreyaSans-Regular.ttf"]];
    CTFontManagerRegisterFontsForURL((__bridge CFURLRef)font,kCTFontManagerScopeProcess,NULL);
    return YES;
}
-(NSInteger)visibleRows { return MAX(1,(NSInteger)((NSHeight(self.bounds)-252)/44)); }
-(NSRect)row:(NSInteger)i {
    CGFloat w = MIN(510., NSWidth(self.bounds)-72.);
    CGFloat y = NSHeight(self.bounds)-238.-44.*(i-self.first);
    return NSMakeRect((NSWidth(self.bounds)-w)*.5, y, w, 35.);
}
-(void)text:(NSString *)s rect:(NSRect)r size:(CGFloat)size color:(NSColor *)color {
    NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
    style.alignment = NSTextAlignmentCenter;
    style.lineBreakMode = NSLineBreakByTruncatingTail;
    [s drawInRect:r withAttributes:@{NSFontAttributeName:[NSFont fontWithName:@"AlegreyaSans-Regular" size:size] ?: [NSFont systemFontOfSize:size],
        NSForegroundColorAttributeName:color, NSParagraphStyleAttributeName:style}];
}
-(void)paint {
    NSRect b = self.bounds;
    [NSColor.blackColor setFill]; NSRectFill(b);
    if (self.studio) {
        NSSize image = self.studio.size;
        CGFloat scale = MAX(NSWidth(b)/image.width, NSHeight(b)/image.height);
        NSRect cover = NSMakeRect((NSWidth(b)-image.width*scale)/2,(NSHeight(b)-image.height*scale)/2,image.width*scale,image.height*scale);
        [self.studio drawInRect:cover fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:.36];
    }
    CGFloat h = NSHeight(b), w = NSWidth(b);
    [self.logo drawInRect:NSMakeRect((w-64)/2,h-82,64,64) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
    [self text:self.heading rect:NSMakeRect(20,h-124,w-40,35) size:30 color:NSColor.whiteColor];
    NSMutableParagraphStyle *messageStyle=[NSMutableParagraphStyle new];
    messageStyle.alignment=NSTextAlignmentCenter;messageStyle.lineBreakMode=NSLineBreakByWordWrapping;
    [self.subtitle drawInRect:NSMakeRect(24,h-207,w-48,76) withAttributes:@{NSFontAttributeName:[NSFont systemFontOfSize:18],NSForegroundColorAttributeName:[NSColor colorWithWhite:.91 alpha:1],NSParagraphStyleAttributeName:messageStyle}];
    if (self.entry) {
        NSRect field = [self row:0];
        [[NSColor colorWithWhite:.1 alpha:.9] setFill]; NSRectFill(field);
        [[NSColor colorWithWhite:.9 alpha:1] setStroke]; NSFrameRect(field);
        [self text:[self.entry stringByAppendingString:@"▏"] rect:NSInsetRect(field,8,4) size:22 color:NSColor.whiteColor];
    }
    NSInteger offset = self.entry ? 1 : 0;
    self.first = MIN(self.first, MAX(0,(NSInteger)self.labels.count-[self visibleRows]+offset));
    NSInteger end = MIN((NSInteger)self.labels.count,self.first+[self visibleRows]-offset);
    for (NSInteger i=self.first; i<end; i++) {
        NSRect r = [self row:i+offset];
        BOOL hot = i==self.selection;
        [[NSColor colorWithSRGBRed:.53 green:.48 blue:.42 alpha:1] setFill]; NSRectFill(NSOffsetRect(r,0,-3));
        [[NSColor colorWithSRGBRed:hot?.98:.87 green:hot?.95:.84 blue:hot?.85:.78 alpha:1] setFill]; NSRectFill(r);
        [self text:self.labels[i] rect:NSInsetRect(r,8,4) size:22 color:[NSColor colorWithWhite:.10 alpha:1]];
    }
    if (end < (NSInteger)self.labels.count || self.first>0) {
        [self text:[NSString stringWithFormat:@"%ld–%ld / %lu", (long)self.first+1,(long)end,(unsigned long)self.labels.count]
             rect:NSMakeRect(16,6,w-32,24) size:16 color:NSColor.whiteColor];
    }
}
// Keep the single offscreen layout identical for both presentation APIs.
-(BOOL)present {
    NSRect pixels = [self convertRectToBacking:self.bounds];
    NSUInteger width = (NSUInteger)llround(NSWidth(pixels)), height = (NSUInteger)llround(NSHeight(pixels));
    if (!width || !height || !self.window.visible || self.window.miniaturized || !(self.window.occlusionState & NSWindowOcclusionStateVisible)) return YES;
    NSUInteger stride = (width*4+255)&~(NSUInteger)255;
    NSMutableData *data = [NSMutableData dataWithLength:stride*height];
    CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef bitmap = CGBitmapContextCreate(data.mutableBytes,width,height,8,stride,color,kCGBitmapByteOrder32Little|kCGImageAlphaPremultipliedFirst);
    CGColorSpaceRelease(color);
    if (!bitmap) return NO;
    CGContextScaleCTM(bitmap,width/NSWidth(self.bounds),height/NSHeight(self.bounds));
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:bitmap flipped:NO];
    [self paint];
    [NSGraphicsContext restoreGraphicsState];
    CGContextRelease(bitmap);
    if (self.surface) {
        self.surface.drawableSize = CGSizeMake(width,height);
        id<CAMetalDrawable> drawable = [self.surface nextDrawable];
        if (!drawable) return YES; // Retry when the window becomes drawable.
        id<MTLBuffer> buffer = [self.surface.device newBufferWithBytes:data.bytes length:data.length options:MTLResourceStorageModeShared];
        id<MTLCommandBuffer> command = [self.queue commandBuffer];
        id<MTLBlitCommandEncoder> blit = [command blitCommandEncoder];
        if (!buffer || !command || !blit) return NO;
        [blit copyFromBuffer:buffer sourceOffset:0 sourceBytesPerRow:stride sourceBytesPerImage:data.length sourceSize:MTLSizeMake(width,height,1)
                   toTexture:drawable.texture destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0,0,0)];
        [blit endEncoding]; [command presentDrawable:drawable]; [command commit];
    } else {
        [self.gl makeCurrentContext];
        glViewport(0,0,(GLsizei)width,(GLsizei)height);
        glWindowPos2i(0,(GLint)height);
        glPixelZoom(1,-1);
        glPixelStorei(GL_UNPACK_ROW_LENGTH,(GLint)(stride/4));
        glDrawPixels((GLsizei)width,(GLsizei)height,GL_BGRA,GL_UNSIGNED_BYTE,data.bytes);
        [self.gl flushBuffer];
    }
    self.dirty = NO;
    return YES;
}
-(NSInteger)hit:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    NSInteger offset = self.entry ? 1 : 0;
    NSInteger end = MIN((NSInteger)self.labels.count,self.first+[self visibleRows]-offset);
    for (NSInteger i=self.first; i<end; i++) if (NSPointInRect(p,[self row:i+offset])) return i;
    return -1;
}
-(void)mouseDown:(NSEvent *)event {
    NSInteger i = [self hit:event];
    if (i>=0) self.result = i;
}
-(void)mouseMoved:(NSEvent *)event {
    NSInteger i = [self hit:event];
    if (i>=0 && i!=self.selection) { self.selection=i; self.dirty=YES; }
}
-(void)scrollWheel:(NSEvent *)event {
    if (self.entry || event.scrollingDeltaY==0) return;
    NSInteger limit = MAX(0,(NSInteger)self.labels.count-[self visibleRows]);
    self.first = MAX(0,MIN(limit,self.first+(event.scrollingDeltaY<0?1:-1)));
    self.selection = MAX(self.first, MIN(self.first+[self visibleRows]-1,self.selection));
    self.dirty=YES;
}
-(void)append:(NSString *)s {
    if (!s.length || [s rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location!=NSNotFound) return;
    if ([[self.entry stringByAppendingString:s] lengthOfBytesUsingEncoding:NSUTF8StringEncoding]<self.capacity) [self.entry appendString:s];
}
-(void)keyDown:(NSEvent *)event {
    if (event.keyCode==53) { self.result=-1; return; }
    if (event.keyCode==36 || event.keyCode==76) { self.result=self.entry?0:self.selection; return; }
    if (self.entry) {
        if (event.keyCode==51 && self.entry.length) [self.entry deleteCharactersInRange:[self.entry rangeOfComposedCharacterSequenceAtIndex:self.entry.length-1]];
        else if ((event.modifierFlags&NSEventModifierFlagCommand) && event.keyCode==9) [self append:[NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString]];
        else if (!(event.modifierFlags&(NSEventModifierFlagCommand|NSEventModifierFlagControl))) [self append:event.characters];
    } else if (event.keyCode==125 || event.keyCode==126) {
        self.selection = MAX(0,MIN((NSInteger)self.labels.count-1,self.selection+(event.keyCode==125?1:-1)));
        self.first = MAX(0,MAX(self.selection-[self visibleRows]+1,MIN(self.selection,self.first)));
    }
    self.dirty=YES;
}
@end

static NSWindow *menuWindow;
static MirrorFrontMenu *menuView;
void ww_menu_finish(void) {
    [menuWindow orderOut:nil]; [menuView.gl clearDrawable]; [menuWindow close];
    menuWindow=nil; menuView=nil;
}
static int runMenu(NSString *title, NSString *subtitle, NSArray<NSString *> *labels, NSMutableString *entry, size_t capacity) {
    if (!NSThread.isMainThread || !labels.count || labels.count>INT_MAX || !title || !subtitle) return -2;
    if (!menuWindow) {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp finishLaunching];
        menuWindow=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,800,590)
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable|NSWindowStyleMaskResizable
            backing:NSBackingStoreBuffered defer:NO];
        menuWindow.releasedWhenClosed=NO; menuWindow.minSize=NSMakeSize(490,420);
        menuWindow.acceptsMouseMovedEvents=YES;
        menuView=[[MirrorFrontMenu alloc] initWithFrame:menuWindow.contentView.bounds];
        menuWindow.contentView=menuView; menuWindow.delegate=menuView;
        if (![menuView configure:mirrorMenuRenderer()]) { ww_menu_finish(); return -2; }
        [menuWindow center];
    }
    if (menuView.closing) return -1;
    menuWindow.title=title;
    menuView.heading=title; menuView.subtitle=subtitle; menuView.labels=labels; menuView.entry=entry; menuView.capacity=capacity;
    menuView.selection=0; menuView.first=0; menuView.result=NSIntegerMin; menuView.dirty=YES;
    [menuWindow makeKeyAndOrderFront:nil]; [menuWindow makeFirstResponder:menuView]; [NSApp activateIgnoringOtherApps:YES];
    while (menuView.result==NSIntegerMin) { @autoreleasepool {
        [NSApp updateWindows];
        if (menuView.dirty && ![menuView present]) return -2;
        NSEvent *event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.15] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event.type==NSEventTypeKeyDown && (event.modifierFlags&NSEventModifierFlagCommand) && (event.keyCode==12 || event.keyCode==13)) {
            menuView.closing=YES; return -1;
        }
        if (event) [NSApp sendEvent:event];
    }}
    return (int)menuView.result;
}
int ww_menu_choose(const char *title,const char *subtitle,const char *labels_json,const char *backend) { @autoreleasepool {
    NSData *bytes=[menuString(labels_json) dataUsingEncoding:NSUTF8StringEncoding];
    id labels=bytes?[NSJSONSerialization JSONObjectWithData:bytes options:0 error:NULL]:nil;
    if (![labels isKindOfClass:NSArray.class]) return -2;
    for (id label in labels) if (![label isKindOfClass:NSString.class]) return -2;
    return runMenu(menuString(title),menuString(subtitle),labels,nil,0);
}}
int ww_menu_input(const char *title,const char *prompt,const char *initial,const char *backend,char *buffer,size_t capacity) { @autoreleasepool {
    if (!buffer || capacity<2) return -2;
    NSMutableString *entry=[menuString(initial) mutableCopy];
    int choice=runMenu(menuString(title),menuString(prompt),@[@"Continue",@"Back"],entry,capacity);
    if (choice==-2) return -2;
    if (choice!=0) return 0;
    return [entry getCString:buffer maxLength:capacity encoding:NSUTF8StringEncoding]?1:-2;
}}

// Keep installation a file operation. The selected library is only opened by
// a subsequent game session that explicitly enables this package.
int ww_pick_mod(const char *initial,char *buffer,size_t capacity) { @autoreleasepool {
    NSOpenPanel *panel=NSOpenPanel.openPanel;
    panel.title=@"Install a Mirror mod"; panel.message=@"Select the package folder containing mod.json.";
    panel.canChooseFiles=NO; panel.canChooseDirectories=YES; panel.allowsMultipleSelection=NO; panel.prompt=@"Install";
    NSString *start=menuString(initial);
    if ([NSFileManager.defaultManager fileExistsAtPath:start]) panel.directoryURL=[NSURL fileURLWithPath:start isDirectory:YES];
    if ([panel runModal]!=NSModalResponseOK) return 0;
    return [panel.URL.path getCString:buffer maxLength:capacity encoding:NSUTF8StringEncoding]?1:-1;
}}

// This adapter presents the launcher model supplied by Rust. It performs no
// networking and never loads a mod library. Choosing a row or carousel slide
// only changes selection; Play and package operations are explicit actions.
@interface MirrorLauncherImage : NSView
@property(nonatomic,strong) NSImage *image;
@end
@implementation MirrorLauncherImage
-(void)drawRect:(NSRect)dirty {
    [[NSColor colorWithWhite:.075 alpha:1] setFill]; NSRectFill(self.bounds);
    NSRect frame=NSInsetRect(self.bounds,1,1);
    [[NSColor colorWithWhite:.28 alpha:1] setStroke]; NSFrameRect(frame);
    if (self.image) {
        NSSize size=self.image.size;
        if (size.width>0 && size.height>0) {
            CGFloat scale=MIN(NSWidth(frame)/size.width,NSHeight(frame)/size.height);
            NSRect r=NSMakeRect(NSMidX(frame)-size.width*scale/2,NSMidY(frame)-size.height*scale/2,size.width*scale,size.height*scale);
            [self.image drawInRect:r fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
        }
    } else {
        // Deliberate missing-image placeholder, not a stock or invented screenshot.
        CGFloat x=NSMidX(frame), y=NSMidY(frame)+12;
        NSBezierPath *p=[NSBezierPath bezierPathWithRect:NSMakeRect(x-33,y-25,66,50)];
        [p moveToPoint:NSMakePoint(x-27,y-17)];[p lineToPoint:NSMakePoint(x-9,y+2)];
        [p lineToPoint:NSMakePoint(x+3,y-10)];[p lineToPoint:NSMakePoint(x+16,y+8)];[p lineToPoint:NSMakePoint(x+28,y-17)];
        [p moveToPoint:NSMakePoint(x-39,y-32)];[p lineToPoint:NSMakePoint(x+39,y+32)];
        [[NSColor colorWithWhite:.58 alpha:1]setStroke]; p.lineWidth=2;[p stroke];
        NSDictionary *a=@{NSFontAttributeName:[NSFont systemFontOfSize:14],NSForegroundColorAttributeName:NSColor.secondaryLabelColor};
        NSString *s=@"Screenshot not added yet";NSSize t=[s sizeWithAttributes:a];
        [s drawAtPoint:NSMakePoint(x-t.width/2,y-58) withAttributes:a];
    }
}
@end

@interface MirrorLauncherDashboard : NSView <NSTableViewDataSource,NSTableViewDelegate,NSWindowDelegate>
@property(nonatomic,strong) NSArray<NSDictionary *> *instances, *slides;
@property(nonatomic,strong) NSTableView *table;
@property(nonatomic,strong) NSScrollView *scroll;
@property(nonatomic,strong) NSTextField *brand,*version,*heading,*caption,*position,*instanceLabel;
@property(nonatomic,strong) MirrorLauncherImage *picture;
@property(nonatomic,strong) NSPopUpButton *instancePicker;
@property(nonatomic,strong) NSButton *play,*previous,*next,*create,*mods,*install,*updates,*folder;
@property(nonatomic) NSInteger selected,slide,result;
@end
@implementation MirrorLauncherDashboard
-(BOOL)isOpaque{return YES;}
-(NSTextField *)label:(NSString *)text size:(CGFloat)size {
    NSTextField *v=[NSTextField labelWithString:text?:@""];v.font=[NSFont systemFontOfSize:size];
    v.lineBreakMode=NSLineBreakByTruncatingTail;[self addSubview:v];return v;
}
-(NSButton *)button:(NSString *)text action:(SEL)action tag:(NSInteger)tag {
    NSButton *b=[NSButton buttonWithTitle:text target:self action:action];b.tag=tag;
    b.bezelStyle=NSBezelStyleRounded;[self addSubview:b];return b;
}
-(instancetype)initWithModel:(NSDictionary *)model selection:(NSInteger)selection {
    if (!(self=[super initWithFrame:NSMakeRect(0,0,1040,650)]))return nil;
    self.instances=model[@"instances"];self.slides=model[@"slides"];
    self.selected=MAX(0,MIN(selection,(NSInteger)self.instances.count-1));self.result=-1;
    self.brand=[self label:@"MIRROR" size:28];self.brand.font=[NSFont boldSystemFontOfSize:28];
    self.version=[self label:model[@"version"] size:12];
    self.table=[[NSTableView alloc]initWithFrame:NSZeroRect];
    NSTableColumn *column=[[NSTableColumn alloc]initWithIdentifier:@"instance"];column.width=210;[self.table addTableColumn:column];
    self.table.headerView=nil;self.table.dataSource=self;self.table.delegate=self;self.table.rowHeight=35;self.table.allowsEmptySelection=NO;
    self.scroll=[[NSScrollView alloc]initWithFrame:NSZeroRect];self.scroll.documentView=self.table;self.scroll.hasVerticalScroller=YES;[self addSubview:self.scroll];
    self.create=[self button:@"New instance…" action:@selector(action:) tag:1];
    self.mods=[self button:@"Manage mods…" action:@selector(action:) tag:2];
    self.install=[self button:@"Install / update mod…" action:@selector(action:) tag:3];
    self.updates=[self button:@"Check for updates…" action:@selector(action:) tag:4];
    self.folder=[self button:@"Open Mods folder" action:@selector(action:) tag:5];
    self.heading=[self label:@"" size:25];self.heading.font=[NSFont boldSystemFontOfSize:25];
    self.caption=[self label:@"" size:14];self.caption.maximumNumberOfLines=2;
    self.picture=[MirrorLauncherImage new];[self addSubview:self.picture];
    self.previous=[self button:@"‹" action:@selector(turn:) tag:-1];self.next=[self button:@"›" action:@selector(turn:) tag:1];
    self.position=[self label:@"" size:12];self.position.alignment=NSTextAlignmentCenter;
    self.instanceLabel=[self label:@"Instance" size:13];
    self.instancePicker=[[NSPopUpButton alloc]initWithFrame:NSZeroRect pullsDown:NO];
    for(NSDictionary *item in self.instances)[self.instancePicker addItemWithTitle:item[@"name"]];
    self.instancePicker.target=self;self.instancePicker.action=@selector(pick:);[self addSubview:self.instancePicker];
    self.play=[self button:@"Play Mirror" action:@selector(action:) tag:0];self.play.keyEquivalent=@"\r";
    [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:self.selected] byExtendingSelection:NO];
    [self.instancePicker selectItemAtIndex:self.selected];[self refreshSlide];[self setFrameSize:self.frame.size];return self;
}
-(void)drawRect:(NSRect)dirty {
    [NSColor.windowBackgroundColor setFill];NSRectFill(self.bounds);
    [[NSColor colorWithWhite:.12 alpha:1]setFill];NSRectFill(NSMakeRect(0,0,244,NSHeight(self.bounds)));
}
-(void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];if(!self.brand)return;CGFloat h=size.height,w=size.width;
    self.brand.frame=NSMakeRect(20,h-61,206,36);self.brand.textColor=NSColor.whiteColor;
    self.version.frame=NSMakeRect(21,h-88,203,22);self.version.textColor=[NSColor colorWithWhite:.72 alpha:1];
    self.scroll.frame=NSMakeRect(16,236,212,MAX(65,h-340));
    NSArray *buttons=@[self.create,self.mods,self.install,self.updates,self.folder];
    for(NSUInteger i=0;i<buttons.count;i++)[(NSButton*)buttons[i] setFrame:NSMakeRect(16,195-i*39,212,31)];
    CGFloat left=269,right=w-25,cw=right-left;
    self.heading.frame=NSMakeRect(left,h-64,cw,34);self.caption.frame=NSMakeRect(left,h-108,cw,38);
    self.picture.frame=NSMakeRect(left,142,cw,MAX(120,h-266));
    self.previous.frame=NSMakeRect(left,101,48,30);self.next.frame=NSMakeRect(right-48,101,48,30);
    self.position.frame=NSMakeRect(left+55,104,cw-110,22);
    self.instanceLabel.frame=NSMakeRect(left,38,60,22);self.instancePicker.frame=NSMakeRect(left+64,32,MAX(130,cw-255),32);
    self.play.frame=NSMakeRect(right-170,29,170,40);self.needsDisplay=YES;
}
-(NSInteger)numberOfRowsInTableView:(NSTableView *)table{return self.instances.count;}
-(id)tableView:(NSTableView *)table objectValueForTableColumn:(NSTableColumn *)column row:(NSInteger)row{return self.instances[row][@"name"];}
-(void)tableViewSelectionDidChange:(NSNotification *)note {
    if(self.table.selectedRow>=0){self.selected=self.table.selectedRow;[self.instancePicker selectItemAtIndex:self.selected];}
}
-(void)pick:(id)sender {self.selected=self.instancePicker.indexOfSelectedItem;[self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:self.selected] byExtendingSelection:NO];}
-(void)refreshSlide {
    NSDictionary *item=self.slides[self.slide];self.heading.stringValue=item[@"title"]?:@"Mirror";
    self.caption.stringValue=item[@"caption"]?:@"";
    NSString *path=item[@"image"];self.picture.image=path.length?[[NSImage alloc]initWithContentsOfFile:path]:nil;
    self.picture.needsDisplay=YES;self.position.stringValue=[NSString stringWithFormat:@"%ld / %lu",(long)self.slide+1,(unsigned long)self.slides.count];
    self.previous.enabled=self.next.enabled=self.slides.count>1;
}
-(void)turn:(NSButton *)sender {self.slide=(self.slide+sender.tag+(NSInteger)self.slides.count)%self.slides.count;[self refreshSlide];}
-(void)action:(NSButton *)sender{self.result=sender.tag;[NSApp stopModal];}
-(BOOL)windowShouldClose:(NSWindow *)window{self.result=-1;[NSApp stopModal];return NO;}
@end

int ww_launcher_dashboard(const char *json,size_t *selected) { @autoreleasepool {
    if(!NSThread.isMainThread||!json||!selected)return -2;
    NSData *data=[menuString(json)dataUsingEncoding:NSUTF8StringEncoding];
    NSDictionary *model=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if(![model isKindOfClass:NSDictionary.class]||![model[@"instances"]isKindOfClass:NSArray.class]||![model[@"slides"]isKindOfClass:NSArray.class])return -2;
    NSArray *instances=model[@"instances"],*slides=model[@"slides"];
    if(!instances.count||instances.count>256||!slides.count||slides.count>1024)return -2;
    for(id v in instances)if(![v isKindOfClass:NSDictionary.class]||![v[@"name"]isKindOfClass:NSString.class])return -2;
    for(id v in slides)if(![v isKindOfClass:NSDictionary.class]||![v[@"title"]isKindOfClass:NSString.class]||![v[@"caption"]isKindOfClass:NSString.class]||![v[@"image"]isKindOfClass:NSString.class])return -2;
    ww_menu_finish();[NSApplication sharedApplication];[NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];[NSApp finishLaunching];
    NSWindow *window=[[NSWindow alloc]initWithContentRect:NSMakeRect(0,0,1040,650) styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable|NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
    window.title=@"Mirror Launcher";window.minSize=NSMakeSize(800,540);window.releasedWhenClosed=NO;
    MirrorLauncherDashboard *view=[[MirrorLauncherDashboard alloc]initWithModel:model selection:*selected];
    view.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;window.contentView=view;window.delegate=view;
    [window center];[window makeKeyAndOrderFront:nil];[NSApp activateIgnoringOtherApps:YES];[NSApp runModalForWindow:window];
    *selected=view.selected;int result=(int)view.result;[window orderOut:nil];[window close];return result;
}}

@interface MirrorLauncherProgress : NSObject <NSWindowDelegate>
@property(nonatomic,strong) NSPanel *window;
@property(nonatomic,strong) NSTextField *message;
@property(nonatomic) BOOL cancelled;
@end
@implementation MirrorLauncherProgress
-(void)cancel:(id)sender {self.cancelled=YES;}
-(BOOL)windowShouldClose:(NSWindow *)window {self.cancelled=YES;return NO;}
@end
static MirrorLauncherProgress *launcherProgress;
int ww_launcher_progress(const char *message, bool finished) { @autoreleasepool {
    if(!NSThread.isMainThread)return 1;
    if(finished){[launcherProgress.window orderOut:nil];[launcherProgress.window close];launcherProgress=nil;return 0;}
    if(!launcherProgress){
        launcherProgress=[MirrorLauncherProgress new];
        NSPanel *panel=[[NSPanel alloc]initWithContentRect:NSMakeRect(0,0,460,130) styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
        panel.title=@"Mirror Launcher";panel.releasedWhenClosed=NO;panel.delegate=launcherProgress;launcherProgress.window=panel;
        NSTextField *label=[NSTextField labelWithString:menuString(message)];label.frame=NSMakeRect(20,88,420,22);launcherProgress.message=label;[panel.contentView addSubview:label];
        NSProgressIndicator *progress=[[NSProgressIndicator alloc]initWithFrame:NSMakeRect(20,61,420,14)];progress.indeterminate=YES;progress.style=NSProgressIndicatorStyleBar;[panel.contentView addSubview:progress];[progress startAnimation:nil];
        NSButton *cancel=[NSButton buttonWithTitle:@"Cancel" target:launcherProgress action:@selector(cancel:)];cancel.bezelStyle=NSBezelStyleRounded;cancel.frame=NSMakeRect(340,15,100,30);[panel.contentView addSubview:cancel];
        [panel center];[panel makeKeyAndOrderFront:nil];
    }
    [NSApp updateWindows];
    NSEvent *event;
    while((event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:NSDate.distantPast inMode:NSDefaultRunLoopMode dequeue:YES]))[NSApp sendEvent:event];
    return launcherProgress.cancelled?1:0;
}}
