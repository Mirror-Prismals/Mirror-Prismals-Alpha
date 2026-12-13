// Cardinal cursor artwork and trail profiles, composited as inexpensive native UI.
// No optical effects, GPU scene invalidation, or work on the audio callback.
#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>

static NSColor *WWCursorColor(NSString *hex) {
 unsigned value=0; if(![hex isKindOfClass:NSString.class])return NSColor.cyanColor;
 if([hex hasPrefix:@"#"])hex=[hex substringFromIndex:1];
 if(hex.length!=6&&hex.length!=8)return NSColor.cyanColor;
 [[NSScanner scannerWithString:hex]scanHexInt:&value];if(hex.length==6)value=(value<<8)|255;
 return [NSColor colorWithSRGBRed:((value>>24)&255)/255. green:((value>>16)&255)/255. blue:((value>>8)&255)/255. alpha:(value&255)/255.];
}
static NSString *WWCursorHex(NSColor *color){color=[color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];return [NSString stringWithFormat:@"%02X%02X%02XFF",(int)lrint(color.redComponent*255),(int)lrint(color.greenComponent*255),(int)lrint(color.blueComponent*255)];}
@interface WWCursorAppearance : NSView <NSWindowDelegate,NSComboBoxDelegate>
@property(nonatomic) BOOL active,hiddenCursor;
@property(nonatomic) NSUInteger request;
@property(nonatomic,strong) NSTimer *timer;
@property(nonatomic,copy) NSString *root,*settingsPath;
@property(nonatomic,strong) NSMutableDictionary *config,*saved;
@property(nonatomic,strong) NSArray *profiles,*icons;
@property(nonatomic,strong) NSMutableArray *points;
@property(nonatomic,strong) NSImage *icon,*roleIcon;
@property(nonatomic,copy) NSString *role,*requestedRole;
@property(nonatomic,strong) NSButton *pianoEnabled;
@property(nonatomic,strong) NSPanel *panel;
@property(nonatomic,strong) NSComboBox *iconChoice;
@property(nonatomic,strong) NSPopUpButton *trailChoice;
@property(nonatomic,strong) NSButton *enabled;
@property(nonatomic,strong) NSSlider *widthSlider,*lifeSlider,*sizeSlider,*glowSlider;
@property(nonatomic,strong) NSColorWell *colorA,*colorB;
@property(nonatomic,strong) NSImageView *preview;
@property(nonatomic,strong) NSTextField *notice;
@end
@implementation WWCursorAppearance
-(BOOL)isFlipped{return YES;}
-(NSView*)hitTest:(NSPoint)p{return nil;}
-(void)setHiddenCursor:(BOOL)value {if(_hiddenCursor==value)return;_hiddenCursor=value;if(value)[NSCursor hide];else[NSCursor unhide];}
-(void)dealloc{[_timer invalidate];if(_hiddenCursor)[NSCursor unhide];}
-(void)syncTimer {
 BOOL run=self.active&&(self.icon!=nil||self.roleIcon!=nil||[self.config[@"enabled"]boolValue]);
 if(run&&!self.timer){__weak WWCursorAppearance *weak=self;self.timer=[NSTimer timerWithTimeInterval:1./60. repeats:YES block:^(NSTimer *t){[weak tick];}];[[NSRunLoop mainRunLoop]addTimer:self.timer forMode:NSRunLoopCommonModes];}
 if(!run){[self.timer invalidate];self.timer=nil;[self.points removeAllObjects];self.hiddenCursor=NO;self.hidden=YES;self.needsDisplay=YES;}
}
-(void)loadIcon {
 NSString *name=self.config[@"icon"];self.icon=nil;if(![name isKindOfClass:NSString.class]||[name isEqual:@"System"]){self.preview.image=nil;[self syncTimer];return;}
 NSString *path=[name hasPrefix:@"/"]?name:[[self.root stringByAppendingPathComponent:@"Art/AudioWorkstation/Cursors"]stringByAppendingPathComponent:name];
 NSData *bytes=[NSData dataWithContentsOfFile:path options:NSDataReadingMappedIfSafe error:nil];
 if(bytes.length>0&&bytes.length<=12*1024*1024){NSImage *image=[[NSImage alloc]initWithData:bytes];if(image.size.width>0&&image.size.height>0&&image.size.width<=2048&&image.size.height<=2048)self.icon=image;}
 self.preview.image=self.icon;[self syncTimer];
}
-(NSDictionary*)profile {NSString *id=self.config[@"trail"];for(NSDictionary *p in self.profiles)if([p[@"id"]isEqual:id])return p;return self.profiles.firstObject?:@{};}
-(void)configure:(NSDictionary*)payload {
 self.active=[payload[@"active"]boolValue];
 if(!self.config&&(![payload[@"root"]isKindOfClass:NSString.class]||![payload[@"path"]isKindOfClass:NSString.class]))return;
 if(!self.config){
  self.root=payload[@"root"];self.settingsPath=payload[@"path"];self.points=[NSMutableArray new];
  NSData *data=[NSData dataWithContentsOfFile:self.settingsPath];id value=data.length<65536?[NSJSONSerialization JSONObjectWithData:data?:[NSData data] options:NSJSONReadingMutableContainers error:nil]:nil;
  self.config=[@{@"piano_cursors":@YES,@"icon":@"System",@"enabled":@NO,@"trail":@"classic_katana",@"width":@17,@"lifetime":@0.22,@"size":@32,@"glow":@0.62,@"color_a":@"E8FBFFFF",@"color_b":@"199CCEFF"}mutableCopy];
  if([value isKindOfClass:NSDictionary.class])for(NSString *key in self.config){id v=value[key];if(([v isKindOfClass:NSString.class]&&[self.config[key]isKindOfClass:NSString.class])||([v isKindOfClass:NSNumber.class]&&[self.config[key]isKindOfClass:NSNumber.class]))self.config[key]=v;}
  self.saved=[self.config mutableCopy];
  NSString *folder=[self.root stringByAppendingPathComponent:@"Art/AudioWorkstation/Cursors"];
  id profiles=[NSJSONSerialization JSONObjectWithData:[NSData dataWithContentsOfFile:[folder stringByAppendingPathComponent:@"trails.json"]]?:[NSData data] options:0 error:nil];self.profiles=[profiles isKindOfClass:NSArray.class]?profiles:@[];
  NSMutableArray *icons=[NSMutableArray arrayWithObject:@"System"];
  for(NSString *style in @[@"outline",@"basic"]){NSArray *files=[[NSFileManager defaultManager]contentsOfDirectoryAtPath:[folder stringByAppendingPathComponent:style] error:nil];for(NSString *file in [files sortedArrayUsingSelector:@selector(compare:)])if([file.pathExtension.lowercaseString isEqual:@"png"])[icons addObject:[style stringByAppendingPathComponent:file]];}
  self.icons=icons;[self loadIcon];
 }
 self.requestedRole=[payload[@"role"]isKindOfClass:NSString.class]?payload[@"role"]:nil;
 NSString *role=[self.config[@"piano_cursors"]boolValue]?self.requestedRole:nil;
 if(![self.role isEqual:role]){self.role=role;self.roleIcon=role?[[NSImage alloc]initWithContentsOfFile:[[self.root stringByAppendingPathComponent:@"Art/AudioWorkstation/Cursors/outline"]stringByAppendingPathComponent:[role stringByAppendingPathExtension:@"png"]]]:nil;}
 [self syncTimer];
 if(!self.active){[self.timer invalidate];self.timer=nil;[self.points removeAllObjects];self.hiddenCursor=NO;self.hidden=YES;[self.panel close];}
 NSUInteger request=[payload[@"request"]unsignedIntegerValue];if(self.active&&request!=self.request){self.request=request;[self openSettings];}
}
-(void)tick {
 NSPoint p=[self convertPoint:self.window.mouseLocationOutsideOfEventStream fromView:nil];
 BOOL overEditor=self.panel.visible&&NSPointInRect(NSEvent.mouseLocation,self.panel.frame);
 BOOL inside=self.active&&!overEditor&&(self.window.isKeyWindow||self.panel.isKeyWindow)&&NSPointInRect(p,self.bounds)&&!self.window.miniaturized&&NSApp.active;
 double now=CACurrentMediaTime(),life=fmin(1.,fmax(.05,[self.config[@"lifetime"]doubleValue]));
 if(!inside){[self.points removeAllObjects];self.hiddenCursor=NO;self.hidden=YES;return;}
 if(self.superview.subviews.lastObject!=self){[self.superview addSubview:self positioned:NSWindowAbove relativeTo:nil];}
 self.hidden=NO;self.hiddenCursor=self.roleIcon!=nil||self.icon!=nil;
 while(self.points.count&&now-[self.points.firstObject[@"t"]doubleValue]>life)[self.points removeObjectAtIndex:0];
 NSDictionary *last=self.points.lastObject;NSPoint old=[last[@"p"]pointValue];
 if(!last||hypot(old.x-p.x,old.y-p.y)>=1.5){[self.points addObject:@{@"p":[NSValue valueWithPoint:p],@"t":@(now)}];if(self.points.count>128)[self.points removeObjectAtIndex:0];}
 self.needsDisplay=YES;
}
-(void)drawRect:(NSRect)dirty {
 if(!self.active)return;double now=CACurrentMediaTime(),life=fmin(1.,fmax(.05,[self.config[@"lifetime"]doubleValue]));
 NSDictionary *profile=[self profile];NSString *style=profile[@"style"]?:@"katana";double width=fmin(64.,fmax(2.,[self.config[@"width"]doubleValue])),glow=fmin(1.,fmax(0.,[self.config[@"glow"]doubleValue]));
 NSColor *ca=WWCursorColor(self.config[@"color_a"]),*cb=WWCursorColor(self.config[@"color_b"]);
 if([self.config[@"enabled"]boolValue])for(NSUInteger i=1;i<self.points.count;i++){
  NSDictionary *a=self.points[i-1],*b=self.points[i];NSPoint p=[a[@"p"]pointValue],q=[b[@"p"]pointValue];double age=fmin(1.,fmax(0.,(now-[b[@"t"]doubleValue])/life));
  double alpha=pow(1.-age,1.5),taper=pow(1.-age,[profile[@"taper"]doubleValue]?:1.);NSColor *color=[ca blendedColorWithFraction:age ofColor:cb]?:ca;
  if([style isEqual:@"spectrum"])color=[NSColor colorWithHue:fmod(now*.15+i*.025,1.) saturation:.8 brightness:1 alpha:1];
  if([style isEqual:@"electric"]){p.x+=sin(i*13.7+now*30)*3;p.y+=cos(i*9.4+now*30)*3;}
  if([style isEqual:@"flame"]){p.x+=sin(i*1.7+now*14)*age*6;p.y-=age*8;}
  for(int layer=0;layer<3;layer++){
   double band=layer==0?1.6:layer==1?1.:.22;double opacity=layer==0?glow*.12:layer==1?.55:.9;
   [[color colorWithAlphaComponent:alpha*opacity]setStroke];NSBezierPath *line=[NSBezierPath bezierPath];line.lineWidth=fmax(.5,width*taper*band);line.lineCapStyle=NSLineCapStyleRound;[line moveToPoint:p];[line lineToPoint:q];[line stroke];
  }
  if(([style isEqual:@"crystal"]||[style isEqual:@"comet"]||[style isEqual:@"flame"])&&i%4==0){
   double radius=fmax(1.,width*.12*(1.-age));NSPoint dot=NSMakePoint(q.x+sin(i*17.)*width*age,q.y+cos(i*9.)*width*age);
   [[color colorWithAlphaComponent:alpha*.65]setFill];if([style isEqual:@"crystal"]){NSBezierPath *diamond=[NSBezierPath bezierPath];[diamond moveToPoint:NSMakePoint(dot.x,dot.y-radius*2)];[diamond lineToPoint:NSMakePoint(dot.x+radius,dot.y)];[diamond lineToPoint:NSMakePoint(dot.x,dot.y+radius*2)];[diamond lineToPoint:NSMakePoint(dot.x-radius,dot.y)];[diamond closePath];[diamond fill];}else[[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(dot.x-radius,dot.y-radius,2*radius,2*radius)]fill];
  }
 }
 NSImage *cursorImage=self.roleIcon?:self.icon;
 if(cursorImage){NSPoint p=[self convertPoint:self.window.mouseLocationOutsideOfEventStream fromView:nil];double size=fmin(96.,fmax(16.,[self.config[@"size"]doubleValue]));double factor=size/fmax(cursorImage.size.width,cursorImage.size.height);double w=cursorImage.size.width*factor,h=cursorImage.size.height*factor;[cursorImage drawInRect:NSMakeRect(p.x-2,p.y-2,w,h) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];}
}
-(NSTextField*)label:(NSString*)text y:(double)y {NSTextField *v=[NSTextField labelWithString:text];v.frame=NSMakeRect(24,y,200,24);[self.panel.contentView addSubview:v];return v;}
-(NSSlider*)slider:(double)value low:(double)low high:(double)high y:(double)y {NSSlider *v=[NSSlider sliderWithValue:value minValue:low maxValue:high target:self action:@selector(changed:)];v.frame=NSMakeRect(225,y,320,24);[self.panel.contentView addSubview:v];return v;}
-(void)openSettings {
 if(self.panel){[self.panel makeKeyAndOrderFront:nil];return;}
 self.saved=[self.config mutableCopy];NSPanel *panel=[[NSPanel alloc]initWithContentRect:NSMakeRect(0,0,580,545) styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];self.panel=panel;panel.title=@"Cursor & Trails";panel.delegate=self;panel.releasedWhenClosed=NO;
 NSVisualEffectView *glass=[[NSVisualEffectView alloc]initWithFrame:panel.contentView.bounds];glass.material=NSVisualEffectMaterialHUDWindow;glass.blendingMode=NSVisualEffectBlendingModeBehindWindow;glass.state=NSVisualEffectStateActive;panel.contentView=glass;
 [self label:@"Cursor icon" y:491];self.iconChoice=[[NSComboBox alloc]initWithFrame:NSMakeRect(225,491,320,26)];[self.iconChoice addItemsWithObjectValues:self.icons];self.iconChoice.stringValue=self.config[@"icon"];self.iconChoice.completes=YES;self.iconChoice.editable=NO;self.iconChoice.delegate=self;[glass addSubview:self.iconChoice];
 self.preview=[[NSImageView alloc]initWithFrame:NSMakeRect(420,421,64,64)];self.preview.image=self.icon;[glass addSubview:self.preview];
 NSButton *import=[NSButton buttonWithTitle:@"Choose image file…" target:self action:@selector(importIcon:)];import.frame=NSMakeRect(225,447,180,30);[glass addSubview:import];
 [self label:@"Cursor size" y:408];self.sizeSlider=[self slider:[self.config[@"size"]doubleValue] low:16 high:96 y:408];
 self.pianoEnabled=[NSButton checkboxWithTitle:@"Piano-roll tool cursors" target:self action:@selector(changed:)];self.pianoEnabled.frame=NSMakeRect(280,365,280,28);self.pianoEnabled.state=[self.config[@"piano_cursors"]boolValue];[glass addSubview:self.pianoEnabled];
 self.enabled=[NSButton checkboxWithTitle:@"Cursor trail enabled" target:self action:@selector(changed:)];self.enabled.frame=NSMakeRect(24,365,230,28);self.enabled.state=[self.config[@"enabled"]boolValue];[glass addSubview:self.enabled];
 [self label:@"Trail preset" y:326];self.trailChoice=[[NSPopUpButton alloc]initWithFrame:NSMakeRect(225,326,320,28) pullsDown:NO];for(NSDictionary *p in self.profiles)[self.trailChoice addItemWithTitle:p[@"name"]];for(NSUInteger i=0;i<self.profiles.count;i++)if([self.profiles[i][@"id"]isEqual:self.config[@"trail"]])[self.trailChoice selectItemAtIndex:i];self.trailChoice.target=self;self.trailChoice.action=@selector(presetChanged:);[glass addSubview:self.trailChoice];
 [self label:@"Width" y:282];self.widthSlider=[self slider:[self.config[@"width"]doubleValue] low:2 high:64 y:282];
 [self label:@"Fade duration" y:240];self.lifeSlider=[self slider:[self.config[@"lifetime"]doubleValue] low:.05 high:1 y:240];
 [self label:@"Glow" y:198];self.glowSlider=[self slider:[self.config[@"glow"]doubleValue] low:0 high:1 y:198];
 [self label:@"Trail colors" y:150];self.colorA=[[NSColorWell alloc]initWithFrame:NSMakeRect(225,146,140,32)];self.colorB=[[NSColorWell alloc]initWithFrame:NSMakeRect(385,146,140,32)];self.colorA.color=WWCursorColor(self.config[@"color_a"]);self.colorB.color=WWCursorColor(self.config[@"color_b"]);for(NSColorWell *c in @[self.colorA,self.colorB]){c.target=self;c.action=@selector(changed:);[glass addSubview:c];}
 self.notice=[NSTextField wrappingLabelWithString:@"Changes preview immediately in the workstation. Apply saves; Cancel restores."];self.notice.frame=NSMakeRect(24,69,525,58);[glass addSubview:self.notice];
 for(NSArray *item in @[@[@"Cancel",@24,NSStringFromSelector(@selector(cancel:))],@[@"Apply",@430,NSStringFromSelector(@selector(apply:))]]){NSButton *b=[NSButton buttonWithTitle:item[0] target:self action:NSSelectorFromString(item[2])];b.frame=NSMakeRect([item[1]doubleValue],22,120,32);[glass addSubview:b];}
 [panel center];[panel makeKeyAndOrderFront:nil];
}
-(void)changed:(id)sender {
 self.config[@"piano_cursors"]=@(self.pianoEnabled.state==NSControlStateValueOn);self.role=[self.config[@"piano_cursors"]boolValue]?self.requestedRole:nil;
 self.roleIcon=self.role?[[NSImage alloc]initWithContentsOfFile:[[self.root stringByAppendingPathComponent:@"Art/AudioWorkstation/Cursors/outline"]stringByAppendingPathComponent:[self.role stringByAppendingPathExtension:@"png"]]]:nil;
 self.config[@"enabled"]=@(self.enabled.state==NSControlStateValueOn);self.config[@"width"]=@(self.widthSlider.doubleValue);self.config[@"lifetime"]=@(self.lifeSlider.doubleValue);self.config[@"size"]=@(self.sizeSlider.doubleValue);self.config[@"glow"]=@(self.glowSlider.doubleValue);self.config[@"color_a"]=WWCursorHex(self.colorA.color);self.config[@"color_b"]=WWCursorHex(self.colorB.color);[self syncTimer];
}
-(void)presetChanged:(id)sender {NSInteger i=self.trailChoice.indexOfSelectedItem;if(i<0||(NSUInteger)i>=self.profiles.count)return;NSDictionary *p=self.profiles[i];self.config[@"trail"]=p[@"id"];self.widthSlider.doubleValue=[p[@"width"]doubleValue];self.lifeSlider.doubleValue=[p[@"lifetime"]doubleValue];self.glowSlider.doubleValue=[p[@"glow"]doubleValue];NSArray *colors=p[@"colors"];if(colors.count){self.colorA.color=WWCursorColor(colors.firstObject);self.colorB.color=WWCursorColor(colors.lastObject);}[self changed:nil];}
-(void)comboBoxSelectionDidChange:(NSNotification*)n {NSInteger i=self.iconChoice.indexOfSelectedItem;if(i>=0&&(NSUInteger)i<self.icons.count){self.config[@"icon"]=self.icons[i];[self loadIcon];}}
-(void)importIcon:(id)sender {
 NSOpenPanel *picker=[NSOpenPanel openPanel];picker.allowedFileTypes=@[@"png",@"jpg",@"jpeg",@"tiff",@"gif"];picker.allowsMultipleSelection=NO;picker.canChooseDirectories=NO;
 [picker beginSheetModalForWindow:self.panel completionHandler:^(NSModalResponse response){if(response!=NSModalResponseOK)return;NSData *data=[NSData dataWithContentsOfURL:picker.URL options:NSDataReadingMappedIfSafe error:nil];NSImage *image=data.length<=12*1024*1024?[[NSImage alloc]initWithData:data]:nil;
  if(!image||image.size.width<=0||image.size.height<=0||image.size.width>2048||image.size.height>2048){self.notice.stringValue=@"Choose an image up to 2048 × 2048 pixels and 12 MB.";return;}
  NSString *dir=[[self.settingsPath stringByDeletingLastPathComponent]stringByAppendingPathComponent:@"Cursors"];NSError *error=nil;[[NSFileManager defaultManager]createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:&error];NSString *path=[dir stringByAppendingPathComponent:[NSString stringWithFormat:@"%@.%@",NSUUID.UUID.UUIDString,picker.URL.pathExtension]];
  if(error||![data writeToFile:path options:NSDataWritingAtomic error:&error]){self.notice.stringValue=error.localizedDescription?:@"Could not import image.";return;}self.config[@"icon"]=path;self.iconChoice.stringValue=path.lastPathComponent;[self loadIcon];
 }];
}
-(void)cancel:(id)sender {self.config=[self.saved mutableCopy];[self loadIcon];[self.panel close];}
-(void)apply:(id)sender {NSError *error=nil;[[NSFileManager defaultManager]createDirectoryAtPath:self.settingsPath.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:&error];NSData *data=[NSJSONSerialization dataWithJSONObject:self.config options:NSJSONWritingPrettyPrinted error:&error];if(error||![data writeToFile:self.settingsPath options:NSDataWritingAtomic error:&error]){self.notice.stringValue=error.localizedDescription?:@"Could not save cursor settings.";return;}self.saved=[self.config mutableCopy];[self.panel close];}
-(void)windowWillClose:(NSNotification*)n {self.config=[self.saved mutableCopy];[self loadIcon];self.panel=nil;self.hiddenCursor=NO;}
@end
static void WWConfigureCursor(NSWindow *window,NSDictionary *payload){
 static char key;WWCursorAppearance *view=objc_getAssociatedObject(window,&key);
 if(![payload isKindOfClass:NSDictionary.class]){if(view)[view configure:@{@"active":@NO}];return;}
 if(!view){view=[[WWCursorAppearance alloc]initWithFrame:window.contentView.bounds];view.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;[window.contentView addSubview:view positioned:NSWindowAbove relativeTo:nil];objc_setAssociatedObject(window,&key,view,OBJC_ASSOCIATION_RETAIN_NONATOMIC);}
 if(view.superview!=window.contentView){[view removeFromSuperview];view.frame=window.contentView.bounds;[window.contentView addSubview:view positioned:NSWindowAbove relativeTo:nil];}
 [view configure:payload];
}
