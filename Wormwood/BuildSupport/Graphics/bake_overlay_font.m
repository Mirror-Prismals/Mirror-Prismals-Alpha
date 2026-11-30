// Offline asset preparation only. Runtime UI never invokes CoreText or a baker.
#import <Foundation/Foundation.h>
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>
int main(int argc,const char **argv){@autoreleasepool{
 if(argc!=2)return 2;NSString *root=[NSString stringWithUTF8String:argv[1]];
 NSURL *fontURL=[NSURL fileURLWithPath:[root stringByAppendingPathComponent:@"Procedures/Fonts/AlegreyaSans-Regular.ttf"]];
 if(!CTFontManagerRegisterFontsForURL((__bridge CFURLRef)fontURL,kCTFontManagerScopeProcess,NULL))return 3;
 CTFontRef font=CTFontCreateWithName(CFSTR("AlegreyaSans-Regular"),32,NULL);
 size_t width=1024,height=1024;uint8_t *pixels=calloc(width*height,4);CGColorSpaceRef cs=CGColorSpaceCreateDeviceRGB();
 CGContextRef ctx=CGBitmapContextCreate(pixels,width,height,8,width*4,cs,kCGImageAlphaPremultipliedLast|kCGBitmapByteOrder32Big);
 CGContextSetRGBFillColor(ctx,1,1,1,1);CGContextSetShouldAntialias(ctx,true);
 NSMutableArray *glyphs=[NSMutableArray new];
 for(int i=0;i<100;i++){
  UniChar ch=i<95?32+i:(UniChar[]){0x2014,0x2013,0x2018,0x2019,0x2026}[i-95];CGGlyph glyph;
  if(!CTFontGetGlyphsForCharacters(font,&ch,&glyph,1))return 4;
  CGSize advance;CTFontGetAdvancesForGlyphs(font,kCTFontOrientationHorizontal,&glyph,&advance,1);
  CGPoint pos=CGPointMake((i%16)*64+4,height-(i/16)*64-44);
  CTFontDrawGlyphs(font,&glyph,&pos,1,ctx);
  [glyphs addObject:@{@"code":@(ch),@"advance":@(advance.width)}];
 }
 NSURL *logoURL=[NSURL fileURLWithPath:[root stringByAppendingPathComponent:@"Procedures/Assets/PauseMenu/title_logo.png"]];
 CGImageSourceRef source=CGImageSourceCreateWithURL((__bridge CFURLRef)logoURL,NULL);if(!source)return 5;
 CGImageRef logo=CGImageSourceCreateImageAtIndex(source,0,NULL);if(!logo)return 6;
 CGContextDrawImage(ctx,CGRectMake(0,height-448-140,140,140),logo);
 // Pack the same baked sources as Cocoa with gutters between sprite cells.
 NSDictionary *drag=@{
  @"Edison":@[@144,@448,@192,@192], @"Panel0":@[@340,@448,@96,@96],
  @"CompLaneIvory":@[@440,@448,@96,@96], @"GemMeter_Ivory":@[@540,@448,@96,@192],
  @"StockEQ0":@[@640,@448,@128,@128], @"AluminumClip":@[@772,@448,@248,@58],
  @"BlackAluminumClip":@[@772,@510,@248,@58], @"LiquidInkClip":@[@772,@572,@248,@58]
 };
 NSString *dragRoot=[root stringByAppendingPathComponent:@"Art/AudioWorkstation/Baked/Drag"];
 for(NSString *name in drag){
  NSURL *url=[NSURL fileURLWithPath:[dragRoot stringByAppendingPathComponent:[name stringByAppendingString:@".png"]]];
  CGImageSourceRef spriteSource=CGImageSourceCreateWithURL((__bridge CFURLRef)url,NULL);
  if(!spriteSource){NSLog(@"Missing baked drag image %@",name);return 7;}
  CGImageRef sprite=CGImageSourceCreateImageAtIndex(spriteSource,0,NULL);CFRelease(spriteSource);
  if(!sprite){NSLog(@"Invalid baked drag image %@",name);return 8;}
  NSArray *r=drag[name];double h=[r[3] doubleValue];
  CGContextDrawImage(ctx,CGRectMake([r[0] doubleValue],height-[r[1] doubleValue]-h,[r[2] doubleValue],h),sprite);
  CGImageRelease(sprite);
 }
 NSURL *titleURL=[NSURL fileURLWithPath:[root stringByAppendingPathComponent:@"Procedures/Title/mirror.png"]];
 CGImageSourceRef titleSource=CGImageSourceCreateWithURL((__bridge CFURLRef)titleURL,NULL);if(!titleSource)return 9;
 CGImageRef titleImage=CGImageSourceCreateImageAtIndex(titleSource,0,NULL);if(!titleImage)return 10;
 CGContextDrawImage(ctx,CGRectMake(0,height-640-300,1024,300),titleImage);CGImageRelease(titleImage);CFRelease(titleSource);
 CGContextSetRGBFillColor(ctx,1,1,1,1);CGContextFillRect(ctx,CGRectMake(width-1,0,1,1));
 NSString *out=[root stringByAppendingPathComponent:@"Procedures/Fonts/DesktopOverlay"];
 [[NSFileManager defaultManager]createDirectoryAtPath:out withIntermediateDirectories:YES attributes:nil error:nil];
 [[NSData dataWithBytes:pixels length:width*height*4]writeToFile:[out stringByAppendingPathComponent:@"atlas.rgba8"] atomically:YES];
 NSDictionary *manifest=@{@"width":@(width),@"height":@(height),@"cell":@64,@"font_size":@32,@"baseline":@44,@"left":@4,@"glyphs":glyphs,@"logo":@[@0,@448,@140,@140],@"title_logo":@[@0,@640,@1024,@300],@"drag":drag,@"edison":drag[@"Edison"]};
 [[NSJSONSerialization dataWithJSONObject:manifest options:NSJSONWritingPrettyPrinted error:nil]writeToFile:[out stringByAppendingPathComponent:@"atlas.json"] atomically:YES];
 CGImageRef image=CGBitmapContextCreateImage(ctx);NSURL *png=[NSURL fileURLWithPath:@"/tmp/mirror-overlay-atlas.png"];
 CGImageDestinationRef dst=CGImageDestinationCreateWithURL((__bridge CFURLRef)png,CFSTR("public.png"),1,NULL);CGImageDestinationAddImage(dst,image,NULL);CGImageDestinationFinalize(dst);
 CFRelease(dst);CGImageRelease(image);CGImageRelease(logo);CFRelease(source);CFRelease(font);CGContextRelease(ctx);CGColorSpaceRelease(cs);free(pixels);
}return 0;}
