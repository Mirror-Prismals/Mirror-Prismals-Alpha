#import <Cocoa/Cocoa.h>
#include <assert.h>
extern NSImage *ww_workstation_liquid_image(NSString*,NSNumber*);
@interface MirrorPluginSurface:NSView
@property(nonatomic,strong) NSDictionary *payload;
@property(nonatomic,strong) NSFont *font;
@property(nonatomic,strong) NSString *assetRoot;
@end
int main(int argc,const char **argv){@autoreleasepool {
 assert(argc==3||argc==4);[NSApplication sharedApplication];
 NSString *root=@(argv[1]),*out=@(argv[2]);
 [[NSFileManager defaultManager]createDirectoryAtPath:out withIntermediateDirectories:YES attributes:nil error:nil];
 NSColor *reference=nil;
 for(NSArray *item in @[@[@"burgundy",@0x371d2e],@[@"ocean",@0x175880],@[@"forest",@0x20533e],@[@"white",@0xffffff],@[@"black",@0]]){
  NSImage *image=ww_workstation_liquid_image(root,item[1]);assert(image);
  NSBitmapImageRep *bitmap=[NSBitmapImageRep imageRepWithData:image.TIFFRepresentation];assert(bitmap);
  NSColor *rim=[[bitmap colorAtX:bitmap.pixelsWide/2 y:bitmap.pixelsHigh/24]colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
  if(reference){assert(fabs(reference.redComponent-rim.redComponent)<.025);assert(fabs(reference.greenComponent-rim.greenComponent)<.025);assert(fabs(reference.blueComponent-rim.blueComponent)<.025);}else reference=rim;
  NSData *png=[bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
  assert([png writeToFile:[out stringByAppendingPathComponent:[item[0]stringByAppendingString:@".png"]] atomically:YES]);
 }
 puts("Native color previews preserve the porcelain rim");
 if(argc==4){
  NSData *data=[NSData dataWithContentsOfFile:@(argv[3])];assert(data);
  NSDictionary *payload=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];assert(payload);
  MirrorPluginSurface *view=[[MirrorPluginSurface alloc]initWithFrame:NSMakeRect(0,0,960,600)];
  view.font=[NSFont systemFontOfSize:14];view.assetRoot=root;view.payload=payload;
  NSImage *canvas=[[NSImage alloc]initWithSize:view.frame.size];[canvas lockFocusFlipped:YES];[view drawRect:view.bounds];[canvas unlockFocus];
  NSBitmapImageRep *bitmap=[NSBitmapImageRep imageRepWithData:canvas.TIFFRepresentation];
  assert([[bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}]writeToFile:[out stringByAppendingPathComponent:@"color-settings.png"] atomically:YES]);
 }
}}
