// Offline black-paper removal for the authored title photograph.
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <CoreGraphics/CoreGraphics.h>
int main(int argc,char **argv){@autoreleasepool{
 if(argc!=2)return 2;NSString *root=[NSString stringWithUTF8String:argv[1]];
 NSURL *in=[NSURL fileURLWithPath:[root stringByAppendingPathComponent:@"Procedures/Assets/PauseMenu/title_logo.png"]];
 CGImageSourceRef src=CGImageSourceCreateWithURL((__bridge CFURLRef)in,NULL);if(!src)return 3;
 CGImageRef image=CGImageSourceCreateImageAtIndex(src,0,NULL);size_t w=CGImageGetWidth(image),h=CGImageGetHeight(image);
 uint8_t *data=calloc(w*h,4);CGColorSpaceRef cs=CGColorSpaceCreateDeviceRGB();
 CGContextRef ctx=CGBitmapContextCreate(data,w,h,8,w*4,cs,kCGImageAlphaPremultipliedLast|kCGBitmapByteOrder32Big);CGContextDrawImage(ctx,CGRectMake(0,0,w,h),image);
 size_t x0=w,y0=h,x1=0,y1=0;
 for(size_t y=0;y<h;y++)for(size_t x=0;x<w;x++){
  uint8_t *p=data+(y*w+x)*4;double l=MAX(p[0],MAX(p[1],p[2]))/255.;
  double t=fmax(0,fmin(1,(l-.40)/.10));t=t*t*(3-2*t);
  // Quartz storage has bottom-up rows. Limit the mask to the lettering band.
  if(x<w*.12||x>w*.91||y<h*.36||y>h*.62)t=0;
  for(int c=0;c<4;c++)p[c]=round(p[c]*t);
  if(p[3]){x0=MIN(x0,x);y0=MIN(y0,y);x1=MAX(x1,x);y1=MAX(y1,y);}
 }
 if(x1<=x0||y1<=y0)return 4;
 CGImageRef full=CGBitmapContextCreateImage(ctx);CGImageRef cropped=CGImageCreateWithImageInRect(full,CGRectMake(x0,y0,x1-x0+1,y1-y0+1));
 NSString *dir=[root stringByAppendingPathComponent:@"Procedures/Title"];[NSFileManager.defaultManager createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:NULL];
 NSURL *out=[NSURL fileURLWithPath:[dir stringByAppendingPathComponent:@"mirror.png"]];CGImageDestinationRef dst=CGImageDestinationCreateWithURL((__bridge CFURLRef)out,CFSTR("public.png"),1,NULL);CGImageDestinationAddImage(dst,cropped,NULL);BOOL ok=CGImageDestinationFinalize(dst);
 CFRelease(dst);CGImageRelease(cropped);CGImageRelease(full);CGContextRelease(ctx);CGColorSpaceRelease(cs);CGImageRelease(image);CFRelease(src);free(data);return ok?0:5;
}}
