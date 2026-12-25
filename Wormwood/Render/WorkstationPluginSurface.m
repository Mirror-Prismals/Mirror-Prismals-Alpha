// Cardinal UIOnly lettering and original U-Shaping plot. All hit handling lives
// in Rust; this view is pass-through and never modifies the authored gem image.
#import <Cocoa/Cocoa.h>
#import <CoreText/CoreText.h>
#import <objc/runtime.h>
#import <math.h>
#import "WorkstationAccessibility.m"
static NSRect WWPluginRect(NSArray *r){return NSMakeRect([r[0] doubleValue],[r[1] doubleValue],[r[2] doubleValue],[r[3] doubleValue]);}
extern bool ww_panel_copy(uint64_t token, unsigned char *dst, size_t len);
extern NSImage *ww_workstation_browser_art(NSString*,NSDictionary*,NSFont*);
extern NSImage *ww_workstation_liquid_image(NSString*,NSNumber*);
// Native within-window blur composites the existing image only. It does not
// request world redraws, light probes, optical traces or new baked artwork.
@interface MirrorFrostedGlass:NSVisualEffectView
@end
@implementation MirrorFrostedGlass
-(NSView*)hitTest:(NSPoint)p{return nil;}
@end
// Crop the shipped Ruby thumbnail; examples only transform existing pixels.
static void WWRubyCrop(NSImage *image,NSRect source,NSRect target){
 NSSize size=image.size;
 NSRect crop=NSMakeRect(source.origin.x*size.width/360.,(200.-NSMaxY(source))*size.height/200.,source.size.width*size.width/360.,source.size.height*size.height/200.);
 [image drawInRect:target fromRect:crop operation:NSCompositingOperationSourceOver fraction:1. respectFlipped:YES hints:nil];
}
// Convert the shipped scene-linear pixels with the same fixed AgX display LUT
// as the baked compositor. This samples artwork; it never evaluates lighting.
static void WWPageGemDisplay(const float *lut,const float *rgb,unsigned char *out){
 const double matrix[3][3]={{.55937113331007726,.3047833466230091,.13584556048047705},
  {.07622070548350629,.78797177010284625,.13580746617472153},
  {.065526711778770175,.16454675460372409,.76992650165037446}};
 int low[3],high[3],order[3]={0,1,2};double f[3];
 for(int c=0;c<3;c++){
  double working=0.;for(int k=0;k<3;k++)working+=matrix[c][k]*rgb[k];
  double p=fmax(0.,fmin(1.,log2(fmax(working,1.17549435e-38))*.0400000028+.498957247))*56.;
  low[c]=(int)floor(p);high[c]=MIN(low[c]+1,56);f[c]=p-low[c];
 }
 for(int a=0;a<2;a++)for(int b=a+1;b<3;b++)if(f[order[b]]>f[order[a]]){int n=order[a];order[a]=order[b];order[b]=n;}
 int v[4][3];for(int c=0;c<3;c++)for(int i=0;i<4;i++)v[i][c]=low[c];
 v[1][order[0]]=high[order[0]];
 for(int c=0;c<3;c++)v[2][c]=v[1][c];v[2][order[1]]=high[order[1]];
 for(int c=0;c<3;c++)v[3][c]=high[c];
 double w[4]={1.-f[order[0]],f[order[0]]-f[order[1]],f[order[1]]-f[order[2]],f[order[2]]};
 for(int c=0;c<3;c++){
  double encoded=0.;for(int i=0;i<4;i++)encoded+=lut[((v[i][2]*57+v[i][1])*57+v[i][0])*4+c]*w[i];
  double linear=pow(fmax(encoded,0.),2.4);
  double display=linear>.00303993467?pow(linear,.416666657)*1.05499995-.0549999997:linear*12.9232101;
  out[c]=(unsigned char)lrint(fmax(0.,fmin(1.,display))*255.);
 }
}
static NSImage *WWBakedKeyboardImage(NSString *root,BOOL active,BOOL panel){
 if(!root)return nil;
 static NSCache *cache;static dispatch_once_t once;dispatch_once(&once,^{cache=[NSCache new];cache.totalCostLimit=8*1024*1024;});
 NSString *key=[NSString stringWithFormat:@"%@:%d:%d",root,active,panel];
 NSImage *cached=[cache objectForKey:key];if(cached)return cached;
 NSString *directory=[root stringByAppendingPathComponent:@"Art/AudioWorkstation/Baked"];
 NSData *json=[NSData dataWithContentsOfFile:[directory stringByAppendingPathComponent:@"manifest.json"]];
 if(!json||json.length>1024*1024)return nil;
 NSDictionary *manifest=[NSJSONSerialization JSONObjectWithData:json options:0 error:nil];
 if(![manifest isKindOfClass:NSDictionary.class]||[manifest[@"schema"]integerValue]!=1)return nil;
 NSDictionary *entry=nil;
 for(NSDictionary *candidate in manifest[@"entries"]){
  if(![candidate isKindOfClass:NSDictionary.class])continue;
  if((panel && [candidate[@"name"]isEqual:@"Panel0"]) || (!panel && [candidate[@"root"]longLongValue]==2911427&&[candidate[@"material"]unsignedIntegerValue]==(active?12704:2911387))){entry=candidate;break;}
 }
 if(!entry)return nil;
 NSUInteger edge=[entry[@"edge"]unsignedIntegerValue];
 unsigned long long offset=[entry[@"offset"]unsignedLongLongValue];
 if(edge<16||edge>1024||offset>ULLONG_MAX/16)return nil;
 NSUInteger length=edge*edge*32;
 if([entry[@"bytes"]unsignedLongLongValue]!=length)return nil;
 NSFileHandle *handle=[NSFileHandle fileHandleForReadingAtPath:[directory stringByAppendingPathComponent:@"images.rgba32f"]];
 if(!handle)return nil;
 NSError *error=nil;BOOL positioned=[handle seekToOffset:offset*16 error:&error];
 NSData *pixels=positioned?[handle readDataUpToLength:length error:&error]:nil;[handle closeAndReturnError:nil];
 NSData *lookup=[NSData dataWithContentsOfFile:[root stringByAppendingPathComponent:@"Art/AudioWorkstation/GemPanels/GemPanels_AgX.bin"] options:NSDataReadingMappedIfSafe error:nil];
 if(error||pixels.length!=length||lookup.length!=57*57*57*16)return nil;
 NSBitmapImageRep *bitmap=[[NSBitmapImageRep alloc]initWithBitmapDataPlanes:NULL pixelsWide:edge pixelsHigh:edge bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:NSBitmapFormatAlphaNonpremultiplied bytesPerRow:edge*4 bitsPerPixel:32];
 if(!bitmap)return nil;
 const float *source=pixels.bytes,*lut=lookup.bytes;unsigned char *dest=bitmap.bitmapData;
 for(NSUInteger y=0;y<edge;y++)for(NSUInteger x=0;x<edge;x++){
  // Shader coordinates have +Y upward; NSBitmapImageRep begins at the top.
  NSUInteger row=edge-1-y;const float *color=source+(row*edge*2+x)*4,*coverage=color+edge*4;
  unsigned char *p=dest+(y*edge+x)*4;
  if(!isfinite(coverage[3])||!isfinite(color[0])||!isfinite(color[1])||!isfinite(color[2])||!isfinite(color[3]))return nil;
  if(coverage[3]<.5||color[3]<=0.){p[0]=p[1]=p[2]=p[3]=0;continue;}
  WWPageGemDisplay(lut,color,p);p[3]=255;
 }
 NSImage *image=[[NSImage alloc]initWithSize:NSMakeSize(edge,edge)];[image addRepresentation:bitmap];
 [cache setObject:image forKey:key cost:edge*edge*4];return image;
}
static NSImage *WWPageGemImage(NSString *root,BOOL active){return WWBakedKeyboardImage(root,active,NO);}
@interface MirrorPluginSurface:NSView
@property(nonatomic,strong) NSDictionary *payload;
@property(nonatomic,strong) NSMutableArray<MirrorFrostedGlass*> *glass;
@property(nonatomic,strong) NSFont *font;
@property(nonatomic,strong) NSFont *iconFont;
@property(nonatomic,strong) NSCache *previewImages;
@property(nonatomic,strong) NSDictionary<NSString *,NSImage *> *pianoKeys;
@property(nonatomic,strong) NSString *assetRoot;
@end
@implementation MirrorPluginSurface
-(BOOL)isFlipped{return YES;}
-(BOOL)isOpaque{return NO;}
-(BOOL)acceptsFirstResponder{return NO;}
-(NSView*)hitTest:(NSPoint)p{return nil;}
-(void)label:(NSString*)text rect:(NSRect)r size:(double)size centered:(BOOL)center color:(NSColor*)color{
 NSFont *font=CFBridgingRelease(CTFontCreateCopyWithAttributes((__bridge CTFontRef)self.font,size,NULL,NULL));
 NSMutableParagraphStyle *paragraph=[NSMutableParagraphStyle new];BOOL rtl=[self.payload[@"accessibility_config"][@"rtl"]boolValue];paragraph.baseWritingDirection=rtl?NSWritingDirectionRightToLeft:NSWritingDirectionLeftToRight;
 NSDictionary *attributes=@{NSFontAttributeName:font,NSForegroundColorAttributeName:color,NSParagraphStyleAttributeName:paragraph};
 NSString *prefix=text;BOOL truncated=NO;
 while(prefix.length&&[(truncated?[prefix stringByAppendingString:@"..."]:prefix) sizeWithAttributes:attributes].width>r.size.width){
  NSRange last=[prefix rangeOfComposedCharacterSequenceAtIndex:prefix.length-1];prefix=[prefix substringToIndex:last.location];truncated=YES;
 }
 NSString *shown=truncated?[prefix stringByAppendingString:@"..."]:prefix;NSSize s=[shown sizeWithAttributes:attributes];
 [shown drawAtPoint:NSMakePoint(center?NSMidX(r)-s.width*.5:(rtl?NSMaxX(r)-s.width:r.origin.x),NSMidY(r)-s.height*.5) withAttributes:attributes];
}
-(void)lineFrom:(NSPoint)a to:(NSPoint)b width:(double)width color:(NSColor*)color{
 [color setStroke];NSBezierPath *path=[NSBezierPath bezierPath];path.lineWidth=width;[path moveToPoint:a];[path lineToPoint:b];[path stroke];
}
-(void)stock:(NSDictionary*)g{
 BOOL gem=[g[@"gem_surface"] boolValue];
 double c=[g[@"scale"] doubleValue];NSRect r=WWPluginRect(g[@"rect"]),plot=WWPluginRect(g[@"plot"]);
 NSColor *front=[NSColor colorWithSRGBRed:230./255. green:224./255. blue:212./255. alpha:.85];
 NSColor *top=[NSColor colorWithSRGBRed:244./255. green:241./255. blue:232./255. alpha:1.];
 NSColor *side=[NSColor colorWithSRGBRed:207./255. green:198./255. blue:183./255. alpha:1.];
 // Ruby artwork stays visible beneath inexpensive unlit plot/labels.
 NSColor *glyph=gem?top:[NSColor colorWithSRGBRed:.15 green:.15 blue:.15 alpha:1.];
 NSColor *selected=[front blendedColorWithFraction:.45 ofColor:[NSColor colorWithSRGBRed:.18 green:.52 blue:.95 alpha:1.]];
 if(!gem){[side setFill];NSRectFill(NSOffsetRect(r,-8*c,-8*c));[([g[@"selected"] boolValue]?selected:front) setFill];NSRectFill(r);}
 if(!gem){[[NSColor colorWithSRGBRed:(207./255.)*.72 green:(198./255.)*.72 blue:(183./255.)*.72 alpha:1.]setFill];NSRectFill(NSInsetRect(plot,-6*c,-6*c));}
 if([g[@"vu_meter"]boolValue]){
  // Persistent offline Real Summer artwork. Needle/readout are unlit UI only;
  // never recapture illumination or perform optics for a meter update.
  if(!self.previewImages){self.previewImages=[NSCache new];self.previewImages.totalCostLimit=32*1024*1024;}
  NSString *key=@"stock-real-summer-vu";
  NSImage *image=[self.previewImages objectForKey:key];
  if(!image){image=[[NSImage alloc]initWithContentsOfFile:[self.assetRoot stringByAppendingPathComponent:@"Art/AudioWorkstation/VuMeter/real-summer.png"]];if(image)[self.previewImages setObject:image forKey:key];}
  const double scale=MIN(plot.size.width/274.,plot.size.height/138.);
  NSRect dial=NSMakeRect(NSMidX(plot)-137.*scale,NSMidY(plot)-69.*scale,274.*scale,138.*scale);
  if(image){[NSGraphicsContext saveGraphicsState];NSRectClip(dial);
   [image drawInRect:NSMakeRect(dial.origin.x-107.*scale,dial.origin.y-364.*scale,1200.*scale,900.*scale) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1. respectFlipped:YES hints:nil];
   [NSGraphicsContext restoreGraphicsState];}
  const double angle=(140.-100.*[g[@"position"]doubleValue])*M_PI/180.;
  NSPoint pivot=NSMakePoint(dial.origin.x+(244.4-107.)*scale,dial.origin.y+(468.9-364.)*scale);
  NSPoint tip=NSMakePoint(pivot.x+.94*76.*cos(angle)*scale,pivot.y-.94*69.55*sin(angle)*scale);
  [self lineFrom:pivot to:tip width:1.5*scale color:[NSColor colorWithSRGBRed:156./255. green:22./255. blue:18./255. alpha:1.]];
  [[NSColor darkGrayColor]setFill];[[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(pivot.x-2.6*scale,pivot.y-2.6*scale,5.2*scale,5.2*scale)]fill];
  // VU, LUFS, true peak, and clip reset use the shared workstation labels.
 }else if([g[@"sidechain"]boolValue]){
  for(NSDictionary *control in g[@"controls"]){
   NSRect box=WWPluginRect(control[@"rect"]);
   [self label:control[@"label"] rect:box size:9*c centered:YES color:glyph];
  }
 }else if([g[@"balance_pan"]boolValue]){
  [self label:g[@"reading"] rect:NSMakeRect(NSMinX(plot),NSMinY(plot),plot.size.width,27*c) size:19*c centered:YES color:glyph];
  double y=NSMidY(plot)+10*c,x=NSMinX(plot)+(.5+.5*[g[@"position"]doubleValue])*plot.size.width;
  [self lineFrom:NSMakePoint(NSMinX(plot),y) to:NSMakePoint(NSMaxX(plot),y) width:2*c color:side];
  [self lineFrom:NSMakePoint(NSMidX(plot),y-5*c) to:NSMakePoint(NSMidX(plot),y+5*c) width:c color:top];
  [self lineFrom:NSMakePoint(x,y-9*c) to:NSMakePoint(x,y+9*c) width:4*c color:glyph];
  [self label:@"L" rect:NSMakeRect(NSMinX(plot),NSMaxY(plot)-12*c,16*c,12*c) size:9*c centered:NO color:glyph];
  [self label:@"R" rect:NSMakeRect(NSMaxX(plot)-16*c,NSMaxY(plot)-12*c,16*c,12*c) size:9*c centered:YES color:glyph];
  for(int i=0;i<2;i++)[self label:g[@"slope_labels"][i] rect:WWPluginRect(g[@"slopes"][i]) size:9*c centered:YES color:glyph];
 }else if([g[@"tuner"]boolValue]){
  [self label:g[@"note"] rect:NSMakeRect(NSMinX(plot),NSMinY(plot)-4*c,plot.size.width,34*c) size:[g[@"note_size"]doubleValue]*c centered:YES color:glyph];
  [self label:g[@"reading"] rect:NSMakeRect(NSMinX(plot),NSMinY(plot)+29*c,plot.size.width,18*c) size:10*c centered:YES color:glyph];
  double y=NSMaxY(plot)-8*c,x=NSMidX(plot)+[g[@"position"]doubleValue]*plot.size.width;
  [self lineFrom:NSMakePoint(NSMinX(plot),y) to:NSMakePoint(NSMaxX(plot),y) width:c color:side];
  for(int i=0;i<=4;i++){double tick=NSMinX(plot)+i*plot.size.width/4.;[self lineFrom:NSMakePoint(tick,y-3*c) to:NSMakePoint(tick,y+3*c) width:c color:top];}
  if([g[@"valid"]boolValue])[self lineFrom:NSMakePoint(x,y-6*c) to:NSMakePoint(x,y+6*c) width:3*c color:glyph];
  for(int i=0;i<2;i++)[self label:g[@"slope_labels"][i] rect:WWPluginRect(g[@"slopes"][i]) size:9*c centered:YES color:glyph];
 }else{
 double low=[g[@"edges"][0] doubleValue],high=[g[@"edges"][1] doubleValue],gain=[g[@"gain_y"] doubleValue],zero=[g[@"zero_y"] doubleValue];
 [self lineFrom:NSMakePoint(NSMinX(plot),zero) to:NSMakePoint(NSMaxX(plot),zero) width:c color:side];
 NSColor *curve=[g[@"bypassed"] boolValue]?top:[NSColor colorWithSRGBRed:244./255. green:241./255. blue:232./255. alpha:1.];
 for(int i=0;i<2;i++){double x=i?high:low;[self lineFrom:NSMakePoint(x,NSMinY(plot)) to:NSMakePoint(x,NSMaxY(plot)) width:c color:top];
  [self lineFrom:NSMakePoint(x-4*c,(gain+zero)*.5) to:NSMakePoint(x+4*c,(gain+zero)*.5) width:5*c color:curve];
  NSRect button=WWPluginRect(g[@"slopes"][i]);if(!gem){[front setFill];NSRectFill(button);}[self label:g[@"slope_labels"][i] rect:button size:9*c centered:YES color:glyph];}
 [self lineFrom:NSMakePoint(low,gain) to:NSMakePoint(high,gain) width:c color:top];
 NSBezierPath *diamond=[NSBezierPath bezierPath];double middle=(low+high)*.5;[diamond moveToPoint:NSMakePoint(middle,gain-5*c)];[diamond lineToPoint:NSMakePoint(middle+5*c,gain)];[diamond lineToPoint:NSMakePoint(middle,gain+5*c)];[diamond lineToPoint:NSMakePoint(middle-5*c,gain)];[diamond closePath];[curve setFill];[diamond fill];
 NSArray *response=g[@"response"];if(response.count){NSBezierPath *path=[NSBezierPath bezierPath];path.lineWidth=2*c;for(NSUInteger i=0;i<response.count;i++){NSPoint p=NSMakePoint([response[i][0] doubleValue],[response[i][1] doubleValue]);if(i)[path lineToPoint:p];else[path moveToPoint:p];}[curve setStroke];[path stroke];}
 }
 for(NSString *key in @[@"bypass",@"remove"]){NSRect b=WWPluginRect(g[key]);BOOL bypass=[key isEqualToString:@"bypass"];NSColor *fill=bypass&&[g[@"bypassed"] boolValue]?top:front;
  if([g[@"selected"]boolValue])fill=[fill blendedColorWithFraction:.45 ofColor:[NSColor colorWithSRGBRed:.18 green:.52 blue:.95 alpha:1.]];
  if([g[bypass?@"bypass_pressed":@"remove_pressed"]boolValue])fill=[fill blendedColorWithFraction:.12 ofColor:NSColor.blackColor];if(!gem){[fill setFill];NSRectFill(b);}[self label:[key isEqualToString:@"bypass"]?@"B":@"X" rect:b size:12*c centered:YES color:glyph];}
 BOOL phase=[g[@"phase"] isKindOfClass:NSArray.class];
 if(phase){NSRect button=WWPluginRect(g[@"phase"]);[self label:g[@"phase_label"] rect:button size:9*c centered:YES color:glyph];}
 [self label:g[@"title"] rect:NSMakeRect(r.origin.x,r.origin.y,r.size.width-(phase?68*c:0),22*c) size:11*c centered:YES color:glyph];
 [self label:([g[@"vu_meter"]boolValue]||[g[@"tuner"]boolValue]||[g[@"balance_pan"]boolValue]||[g[@"sidechain"]boolValue])?g[@"hint"]:@"Drag edges / middle / slopes (dB/oct)" rect:NSMakeRect(r.origin.x,NSMaxY(r),r.size.width,24*c) size:9*c centered:YES color:glyph];
}
// Cache unlit theme paint using the same anchors, warp and smoothstep as
// CardinalTheme.wgsl. No lighting or scene capture is performed here.
-(NSImage*)themePaint:(NSDictionary*)face {
 NSDictionary *g=face[@"theme_gradient"];if(![g isKindOfClass:NSDictionary.class])return nil;
 NSDictionary *identity=@{@"gradient":g,@"color":face[@"color"]};
 NSString *key=[@"theme-paint:" stringByAppendingString:[[NSString alloc]initWithData:[NSJSONSerialization dataWithJSONObject:identity options:NSJSONWritingSortedKeys error:nil] encoding:NSUTF8StringEncoding]];
 if(!self.previewImages){self.previewImages=[NSCache new];self.previewImages.totalCostLimit=32*1024*1024;}
 NSImage *image=[self.previewImages objectForKey:key];if(image)return image;
 const NSInteger w=256,h=128;
 NSBitmapImageRep *rep=[[NSBitmapImageRep alloc]initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:w*4 bitsPerPixel:32];
 if(!rep)return nil;
 NSArray *a=g[@"a"],*b=g[@"b"],*params=g[@"params"],*base=face[@"color"];
 const double anchors[5][2]={{0,0},{1,0},{0,1},{1,1},{.5,.5}};
 int ai=MAX(0,MIN(4,[params[1]intValue])),bi=MAX(0,MIN(4,[params[2]intValue]));
 double warp=fmax(0.,fmin(1.,[params[3]doubleValue]));BOOL enabled=[params[0]doubleValue]>.5,selected=[g[@"selected"]boolValue];
 unsigned char *data=rep.bitmapData;
 for(NSInteger y=0;y<h;y++)for(NSInteger x=0;x<w;x++){
  double u=(x+.5)/w,v=(y+.5)/h,t=0.;
  if(enabled){double px=u+warp*.105*sin(v*6.2831853+u*1.7),py=v+warp*.105*sin(u*6.2831853-v*1.3+.8);
   double da=hypot(px-anchors[ai][0],py-anchors[ai][1]),db=hypot(px-anchors[bi][0],py-anchors[bi][1]);
   t=da/fmax(.0001,da+db)+warp*.065*sin((u+v)*7.+sin(u*4.)*.8);t=fmax(0.,fmin(1.,t));t=t*t*(3.-2.*t);}
  for(int c=0;c<3;c++){double value=enabled?[a[c]doubleValue]*(1.-t)+[b[c]doubleValue]*t:[base[c]doubleValue]/255.;
   if(selected)value=value*.8+.2;
   data[(y*w+x)*4+c]=(unsigned char)lrint(fmax(0.,fmin(1.,value))*255.);}
  data[(y*w+x)*4+3]=255;
 }
 image=[[NSImage alloc]initWithSize:NSMakeSize(w,h)];[image addRepresentation:rep];[self.previewImages setObject:image forKey:key cost:w*h*4];return image;
}
// Preserve Cardinal's five straight segments per rounded corner, rather than
// replacing its row outline with a different native control shape.
-(void)browserFace:(NSDictionary*)face{
 NSRect r=WWPluginRect(face[@"rect"]);if(r.size.width<=0||r.size.height<=0)return;
 if([face[@"baked_panel"]boolValue]){
  NSImage *image=WWBakedKeyboardImage(self.assetRoot,NO,YES);
  if(image){[image drawInRect:r fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1. respectFlipped:YES hints:nil];return;}
 }
 if([face[@"gem"]boolValue]){
  NSImage *image=WWPageGemImage(self.assetRoot,[face[@"active"]boolValue]);
  if(image)[image drawInRect:r fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1. respectFlipped:YES hints:nil];
  return;
 }
 if([face[@"chevron"]boolValue]){
  CGFloat x=NSMidX(r),y=NSMaxY(r);NSArray *rgb=face[@"color"];
  NSBezierPath *marker=[NSBezierPath bezierPath];marker.lineCapStyle=NSLineCapStyleRound;marker.lineJoinStyle=NSLineJoinStyleRound;
  [marker moveToPoint:NSMakePoint(x-4.5,y-8.5)];[marker lineToPoint:NSMakePoint(x,y-3.)];[marker lineToPoint:NSMakePoint(x+4.5,y-8.5)];
  marker.lineWidth=3.8;[[NSColor colorWithWhite:0. alpha:.32]setStroke];[marker stroke];
  marker.lineWidth=2.;[[NSColor colorWithSRGBRed:.5+.5*[rgb[0]doubleValue]/255. green:.5+.5*[rgb[1]doubleValue]/255. blue:.5+.5*[rgb[2]doubleValue]/255. alpha:.88]setStroke];[marker stroke];return;
 }
 if([face[@"polygon"] count]==4){
  NSArray *rgb=face[@"color"];[[NSColor colorWithSRGBRed:[rgb[0]doubleValue]/255. green:[rgb[1]doubleValue]/255. blue:[rgb[2]doubleValue]/255. alpha:[face[@"alpha"]doubleValue]]setFill];
  NSBezierPath *path=[NSBezierPath bezierPath];BOOL first=YES;
  for(NSArray *p in face[@"polygon"]){NSPoint v=NSMakePoint([p[0]doubleValue],[p[1]doubleValue]);if(first){[path moveToPoint:v];first=NO;}else [path lineToPoint:v];}
  [path closePath];[path fill];return;
 }
 double radius=fmin([face[@"radius"]doubleValue],fmin(r.size.width,r.size.height)*.5);
 NSArray *rgb=face[@"color"];[[NSColor colorWithSRGBRed:[rgb[0]doubleValue]/255. green:[rgb[1]doubleValue]/255. blue:[rgb[2]doubleValue]/255. alpha:[face[@"alpha"]doubleValue]]setFill];
 const double halfPi=1.57079632679,pi=3.14159265359;
 double corners[4][3]={{NSMaxX(r)-radius,NSMinY(r)+radius,-halfPi},{NSMaxX(r)-radius,NSMaxY(r)-radius,0.},{NSMinX(r)+radius,NSMaxY(r)-radius,halfPi},{NSMinX(r)+radius,NSMinY(r)+radius,pi}};
 NSBezierPath *path=[NSBezierPath bezierPath];
 for(int corner=0;corner<4;corner++)for(int segment=0;segment<=5;segment++){
  double angle=corners[corner][2]+segment*(halfPi/5.);NSPoint point=NSMakePoint(corners[corner][0]+cos(angle)*radius,corners[corner][1]+sin(angle)*radius);
  if(corner==0&&segment==0)[path moveToPoint:point];else[path lineToPoint:point];
 }
 [path closePath];
 NSImage *paint=[self themePaint:face];
 if(paint){[NSGraphicsContext saveGraphicsState];[path addClip];[paint drawInRect:r fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:[face[@"alpha"]doubleValue] respectFlipped:YES hints:nil];[NSGraphicsContext restoreGraphicsState];}
 else [path fill];
 if([face[@"theme_gradient"] isKindOfClass:NSDictionary.class] && [face[@"theme_gradient"][@"selected"]boolValue]){[[NSColor colorWithWhite:1 alpha:.55]setStroke];path.lineWidth=1.5;[path stroke];}
}
-(void)workspaceDemo:(NSDictionary*)demo{
 if(![demo isKindOfClass:NSDictionary.class])return;
 NSString *key=demo[@"png"];if(![key isKindOfClass:NSString.class])return;
 if(!self.previewImages){self.previewImages=[NSCache new];self.previewImages.totalCostLimit=32*1024*1024;}
 NSImage *ruby=[self.previewImages objectForKey:key];
 if(!ruby){NSData *data=[[NSData alloc]initWithBase64EncodedString:key options:0];ruby=[[NSImage alloc]initWithData:data];if(ruby)[self.previewImages setObject:ruby forKey:key cost:data.length];}
 if(!ruby)return;
 NSRect box=WWPluginRect(demo[@"rect"]);double gap=14.,width=(box.size.width-gap)*.5;
 NSInteger option=[demo[@"option"]integerValue];double seconds=[demo[@"seconds"]doubleValue];
 for(int enabled=0;enabled<2;enabled++){
  NSRect card=NSMakeRect(box.origin.x+enabled*(width+gap),box.origin.y,width,box.size.height);
  [NSGraphicsContext saveGraphicsState];NSRectClip(card);
  NSAffineTransform *transform=[NSAffineTransform transform];[transform translateXBy:card.origin.x yBy:card.origin.y];[transform scaleXBy:width/360. yBy:card.size.height/200.];[transform concat];
  BOOL selected=[demo[@"selected"]boolValue]==(BOOL)enabled;
  [[NSColor colorWithSRGBRed:.06 green:.11 blue:.14 alpha:1]setFill];NSRectFill(NSMakeRect(0,0,360,200));
  NSColor *title=selected?[NSColor colorWithSRGBRed:.55 green:.88 blue:1 alpha:1]:NSColor.whiteColor;
  [self label:option==3?(enabled?@"SQUARE":@"THIN"):(enabled?@"ON":@"OFF") rect:NSMakeRect(10,0,340,22) size:14 centered:NO color:title];
  [[NSColor colorWithSRGBRed:0 green:.5 blue:.5 alpha:1]setFill];NSRectFill(NSMakeRect(4,24,352,160));
  double phase=fmod(seconds,7.)/7.;
  double opening=option==0 ? .5-.5*cos(phase*6.28318530718) : 1.;
  double left=58.*opening,right=63.*opening;
  double contentX=enabled&&option==0?12.+left:70.;
  double contentW=enabled&&option==0?336.-left-right:216.;
  if(option==0&&!enabled){contentX=12.;contentW=336.;}
  [NSGraphicsContext saveGraphicsState];NSRectClip(NSMakeRect(4,62,352,94));
  if(option==1){
   for(int i=0;i<3;i++)WWRubyCrop(ruby,NSMakeRect(80,56,145,18),NSMakeRect(80+i*12,74+i*26,160,18));
  }else{
   for(int i=0;i<3;i++){
    double x=contentX+contentW*(.03+.08*i),w=contentW*.80;
    WWRubyCrop(ruby,NSMakeRect(80,56,145,18),NSMakeRect(x,74+i*26,w,18));
   }
   if(option==2&&enabled){
    // Visibility only: MON stays OFF, no microphone activation is implied.
    double pulse=.7+.3*sin(seconds*3.);
    double reveal=fmin(1.,phase*5.);
    [NSGraphicsContext saveGraphicsState];NSRectClip(NSMakeRect(79,70,150*reveal,88));
    for(int i=0;i<3;i++){
     WWRubyCrop(ruby,NSMakeRect(101,7,25,23),NSMakeRect(79,74+i*26,28,18));
     [self label:@"IN 1" rect:NSMakeRect(109,74+i*26,42,18) size:10 centered:NO color:NSColor.whiteColor];
     [self label:@"MON OFF" rect:NSMakeRect(156,74+i*26,70,18) size:10 centered:NO color:[NSColor colorWithWhite:pulse alpha:1]];
    }
    [NSGraphicsContext restoreGraphicsState];
   }
  }
  [NSGraphicsContext restoreGraphicsState];
  double fold=option==1&&enabled?.5-.5*cos(phase*6.28318530718):0.;
  // Original Ruby panel pixels exchange the corners as Origami folds.
  double hx=66.-62.*fold,hw=220.+124.*fold;
  WWRubyCrop(ruby,NSMakeRect(0,0,360,37),NSMakeRect(option==1?hx:4,24,option==1?hw:352,35));
  WWRubyCrop(ruby,NSMakeRect(65,147,222,48),NSMakeRect(option==1?hx:66,155,option==1?hw:220,29));
  double sy=option==1?24.+35.*fold:59.,sh=option==1?160.-64.*fold:125.;
  if(left>0.2)WWRubyCrop(ruby,NSMakeRect(0,38,66,156),NSMakeRect(4,sy,left,sh));
  if(right>0.2)WWRubyCrop(ruby,NSMakeRect(291,37,64,158),NSMakeRect(356-right,sy,right,sh));
  if(option==3){
   // Resize only the lane in the square example; sample the existing Ruby art.
   double height=38.+34.*(.5-.5*cos(phase*6.28318530718));
   [[NSColor colorWithSRGBRed:.03 green:.08 blue:.09 alpha:1]setFill];NSRectFill(NSMakeRect(70,64,216,88));
   [[NSColor colorWithWhite:1 alpha:.12]setFill];NSRectFill(NSMakeRect(76,72,202,height));
   double side=enabled?28.:8.,handleHeight=enabled?28.:height;
   WWRubyCrop(ruby,NSMakeRect(101,7,25,23),NSMakeRect(78,72+(height-handleHeight)*.5,side,handleHeight));
   WWRubyCrop(ruby,NSMakeRect(80,56,145,18),NSMakeRect(enabled?114:92,78,enabled?150:172,fmax(12.,height-12.)));
  }
  NSString *caption=option==0?(enabled?@"Timeline fits as panels open":@"Panels cover the timeline"):
    option==1?(enabled?@"Panels adapt and share corners":@"Panels keep fixed bounds"):
    option==3?(enabled?@"Track resizes; square stays fixed":@"Thin handle follows track height"):
    (enabled?@"Input controls are visible":@"Input controls are hidden");
  [self label:caption rect:NSMakeRect(8,180,344,20) size:11 centered:YES color:NSColor.whiteColor];
  if(selected){NSBezierPath *outline=[NSBezierPath bezierPathWithRect:NSMakeRect(1,1,358,198)];outline.lineWidth=2;[title setStroke];[outline stroke];}
  [NSGraphicsContext restoreGraphicsState];
 }
}
-(void)drawRect:(NSRect)dirty{
 for(NSDictionary *g in self.payload[@"groups"]){
  [NSGraphicsContext saveGraphicsState];NSRectClip(WWPluginRect(g[@"clip"]));
  for(NSDictionary *face in g[@"browser_faces"])[self browserFace:face];
  for(NSDictionary *art in g[@"preview_artwork"]){
   if(!self.previewImages){self.previewImages=[NSCache new];self.previewImages.totalCostLimit=32*1024*1024;}
   NSMutableDictionary *identity=[art mutableCopy];[identity removeObjectForKey:@"rect"];
   NSString *key=[[NSString alloc]initWithData:[NSJSONSerialization dataWithJSONObject:identity options:NSJSONWritingSortedKeys error:nil] encoding:NSUTF8StringEncoding];
   NSImage *image=[self.previewImages objectForKey:key];if(!image){image=ww_workstation_browser_art(self.assetRoot,art,self.font);if(image)[self.previewImages setObject:image forKey:key cost:image.size.width*image.size.height*4];}
   if(!image)continue;NSRect box=WWPluginRect(art[@"rect"]);NSSize size=image.size;
   double scale=fmin(box.size.width/size.width,box.size.height/size.height);
   [image drawInRect:NSMakeRect(NSMidX(box)-size.width*scale*.5,NSMidY(box)-size.height*scale*.5,size.width*scale,size.height*scale) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1. respectFlipped:YES hints:nil];
  }
  for(NSDictionary *graph in g[@"graphs"])[self stock:graph];
  for(NSDictionary *preview in g[@"preview_images"]){
   NSImage *image=nil;
   if([preview[@"rack_frame"] isKindOfClass:NSNumber.class]){
    if(!self.previewImages){self.previewImages=[NSCache new];self.previewImages.totalCostLimit=32*1024*1024;}
    NSNumber *token=preview[@"rack_frame"];
    image=[self.previewImages objectForKey:token];
    if(!image){
     BOOL full=[preview[@"rack_full"] boolValue];
     NSString *plugin=preview[@"rack_plugin"];
     BOOL star=[plugin isEqualToString:@"starried"];
     BOOL colorPanel=[plugin isEqualToString:@"color-distortion"]||[plugin isEqualToString:@"color-distortion-midi"];
     BOOL hy=[plugin isEqualToString:@"hyacinth"];
     NSInteger w=hy?1440:(colorPanel?(full?1440:1200):(star?1040:(full?1200:1144)));
     NSInteger h=full?((colorPanel||hy)?980:(star?660:820)):(hy?320:240);
     NSBitmapImageRep *bitmap=[[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:w*4 bitsPerPixel:32];
     if(!bitmap||!ww_panel_copy(token.unsignedLongLongValue,bitmap.bitmapData,w*h*4))continue;
     image=[[NSImage alloc]initWithSize:NSMakeSize(w,h)];
     [image addRepresentation:bitmap];
     [self.previewImages setObject:image forKey:token cost:w*h*4];
    }
   }else if([preview[@"keyboard_key"] isKindOfClass:NSString.class]){
    // Load both states once when the piano opens. Payloads can select
    // only these four dictionary entries and never supply a file path.
    if(!self.pianoKeys){
     NSString *root=[self.assetRoot stringByAppendingPathComponent:@"Art/AudioWorkstation/KeyboardPopout"];
     NSMutableDictionary *keys=[NSMutableDictionary dictionary];
     for(NSString *name in @[@"white",@"white_down",@"black",@"black_down"]){
      NSString *path=[root stringByAppendingPathComponent:[name stringByAppendingPathExtension:@"png"]];
      NSImage *art=[[NSImage alloc] initWithContentsOfFile:path];
      if(art)keys[name]=art;
     }
     self.pianoKeys=[keys copy];
    }
    image=self.pianoKeys[preview[@"keyboard_key"]];
   }else{
    NSString *key=preview[@"png"];if(![key isKindOfClass:NSString.class])continue;
    if(!self.previewImages){self.previewImages=[NSCache new];self.previewImages.totalCostLimit=32*1024*1024;}
    image=preview[@"liquid_color"]?ww_workstation_liquid_image(self.assetRoot,preview[@"liquid_color"]):[self.previewImages objectForKey:key];
    if(!image){NSData *data=[[NSData alloc]initWithBase64EncodedString:key options:0];image=[[NSImage alloc]initWithData:data];if(image)[self.previewImages setObject:image forKey:key cost:data.length];}
   }
   if(!image)continue;NSRect box=WWPluginRect(preview[@"rect"]);NSSize size=image.size;
   if(size.width<=0||size.height<=0)continue;double scale=fmin(box.size.width/size.width,box.size.height/size.height);
   NSRect target=NSMakeRect(NSMidX(box)-size.width*scale*.5,NSMidY(box)-size.height*scale*.5,size.width*scale,size.height*scale);
   [image drawInRect:target fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1. respectFlipped:YES hints:nil];
  }
  [self workspaceDemo:g[@"workspace_demo"]];
  for(NSDictionary *item in g[@"gradients"]){NSArray *colors=item[@"colors"];NSArray *a=colors[0],*b=colors[[a isEqual:colors[1]]?3:1];
   NSColor *start=[NSColor colorWithSRGBRed:[a[0] doubleValue]/255. green:[a[1] doubleValue]/255. blue:[a[2] doubleValue]/255. alpha:[a[3] doubleValue]];
   NSColor *end=[NSColor colorWithSRGBRed:[b[0] doubleValue]/255. green:[b[1] doubleValue]/255. blue:[b[2] doubleValue]/255. alpha:[b[3] doubleValue]];
   NSGradient *gradient=[[NSGradient alloc]initWithStartingColor:start endingColor:end];NSRect r=WWPluginRect(item[@"rect"]);
   [NSGraphicsContext saveGraphicsState];NSRectClip(r);[gradient drawFromPoint:r.origin toPoint:[a isEqual:colors[1]]?NSMakePoint(r.origin.x,NSMaxY(r)):NSMakePoint(NSMaxX(r),r.origin.y) options:0];[NSGraphicsContext restoreGraphicsState];
  }
  for(NSDictionary *l in g[@"labels"]){NSArray *rgb=l[@"color"];NSColor *color=[NSColor colorWithSRGBRed:[rgb[0] doubleValue]/255. green:[rgb[1] doubleValue]/255. blue:[rgb[2] doubleValue]/255. alpha:1.];
   if([l[@"selected"] boolValue])color=[NSColor colorWithSRGBRed:143./255. green:184./255. blue:1. alpha:1.];
   if([l[@"icon"] isKindOfClass:NSArray.class]){NSRect icon=WWPluginRect(l[@"icon"]);NSFont *font=CFBridgingRelease(CTFontCreateCopyWithAttributes((__bridge CTFontRef)self.iconFont,icon.size.height,NULL,NULL));
    NSAttributedString *glyph=[[NSAttributedString alloc]initWithString:@"\uF102" attributes:@{NSFontAttributeName:font,NSForegroundColorAttributeName:color}];[glyph drawAtPoint:NSMakePoint(icon.origin.x,NSMidY(icon)-glyph.size.height*.5)];}
   if([l[@"reference_position"] isKindOfClass:NSArray.class] && l[@"baseline"]){
    NSFont *font=CFBridgingRelease(CTFontCreateCopyWithAttributes((__bridge CTFontRef)self.font,[l[@"size"] doubleValue],NULL,NULL));
    NSArray *position=l[@"reference_position"];
    [l[@"text"] drawAtPoint:NSMakePoint([position[0] doubleValue],[l[@"baseline"] doubleValue]-font.ascender) withAttributes:@{NSFontAttributeName:font,NSForegroundColorAttributeName:color}];
   }else{[self label:l[@"text"] rect:WWPluginRect(l[@"rect"]) size:[l[@"size"] doubleValue] centered:[l[@"center"] boolValue] color:color];}}
  [NSGraphicsContext restoreGraphicsState];
 }
}
@end
static char pluginSurfaceAssociation;
bool ww_workstation_plugin_surface(void *nativeWindow,const char *payload,const char *fontPath){
 if(!nativeWindow||!payload)return false;NSWindow *window=(__bridge NSWindow*)nativeWindow;
 id value=[NSJSONSerialization JSONObjectWithData:[[NSString stringWithUTF8String:payload] dataUsingEncoding:NSUTF8StringEncoding] options:NSJSONReadingFragmentsAllowed error:nil];
 MirrorPluginSurface *view=objc_getAssociatedObject(window,&pluginSurfaceAssociation);
 if(value==[NSNull null]){if(view)WWUpdateAccessibility(view,nil);view.hidden=YES;for(NSView *glass in view.glass)glass.hidden=YES;return true;}
 if(![value isKindOfClass:NSDictionary.class])return false;
 if(!view){NSData *data=[NSData dataWithContentsOfFile:[NSString stringWithUTF8String:fontPath]];if(!data)return false;
  CGDataProviderRef provider=CGDataProviderCreateWithCFData((__bridge CFDataRef)data);CGFontRef font=provider?CGFontCreateWithDataProvider(provider):NULL;if(provider)CGDataProviderRelease(provider);if(!font)return false;
  CTFontRef ct=CTFontCreateWithGraphicsFont(font,16,NULL,NULL);CGFontRelease(font);if(!ct)return false;
  view=[[MirrorPluginSurface alloc]initWithFrame:window.contentView.bounds];view.font=CFBridgingRelease(ct);
  view.assetRoot=[[[[NSString stringWithUTF8String:fontPath]stringByDeletingLastPathComponent]stringByDeletingLastPathComponent]stringByDeletingLastPathComponent];
  NSString *iconPath=[[[NSString stringWithUTF8String:fontPath]stringByDeletingLastPathComponent]stringByAppendingPathComponent:@"../MaterialDesign/MaterialIconsRound-Regular.otf"];
  NSData *iconData=[NSData dataWithContentsOfFile:iconPath];if(!iconData)return false;
  CGDataProviderRef ip=CGDataProviderCreateWithCFData((__bridge CFDataRef)iconData);CGFontRef ig=ip?CGFontCreateWithDataProvider(ip):NULL;if(ip)CGDataProviderRelease(ip);if(!ig)return false;
  CTFontRef it=CTFontCreateWithGraphicsFont(ig,21.6,NULL,NULL);CGFontRelease(ig);if(!it)return false;view.iconFont=CFBridgingRelease(it);view.wantsLayer=YES;view.autoresizingMask=NSViewWidthSizable|NSViewHeightSizable;
  [window.contentView addSubview:view positioned:NSWindowBelow relativeTo:nil];objc_setAssociatedObject(window,&pluginSurfaceAssociation,view,OBJC_ASSOCIATION_RETAIN_NONATOMIC);}
 view.frame=window.contentView.bounds;view.payload=value;view.hidden=NO;WWUpdateAccessibility(view,value);
 if(!view.glass)view.glass=[NSMutableArray new];NSUInteger index=0;
 for(NSDictionary *group in value[@"groups"])for(NSArray *rect in group[@"frosted_glass"]){
  if(index>=8)break;
  MirrorFrostedGlass *glass;
  if(index<view.glass.count){glass=view.glass[index];}else{
   glass=[MirrorFrostedGlass new];glass.material=NSVisualEffectMaterialHUDWindow;
   glass.blendingMode=NSVisualEffectBlendingModeWithinWindow;glass.state=NSVisualEffectStateActive;
   glass.wantsLayer=YES;glass.layer.cornerRadius=14.;glass.layer.masksToBounds=YES;glass.layer.borderWidth=1.;glass.layer.borderColor=[NSColor colorWithWhite:1. alpha:.22].CGColor;
   [window.contentView addSubview:glass positioned:NSWindowBelow relativeTo:view];[view.glass addObject:glass];
  }
  glass.frame=[view convertRect:WWPluginRect(rect) toView:window.contentView];glass.hidden=NO;index++;
 }
 while(index<view.glass.count)view.glass[index++].hidden=YES;
 view.needsDisplay=YES;return true;
}

// Cached drag artwork uses the identical plot and labels as the inserted EQ.
void ww_workstation_drag_eq(NSFont *font,NSDictionary *graph){
 MirrorPluginSurface *surface=[MirrorPluginSurface new];surface.font=font;[surface stock:graph];
}
