// Shared between setup and the graphical menu; the engine owns its own renderer.
#import <Cocoa/Cocoa.h>
#import <Metal/Metal.h>

static NSURL *mirrorRendererFile(void) {
    NSURL *support = [[NSFileManager defaultManager] URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject;
    return [[support URLByAppendingPathComponent:@"MirrorPrismals"] URLByAppendingPathComponent:@"menu-graphics.plist"];
}
static NSOpenGLPixelFormat *mirrorGLFormat(void) {
    NSOpenGLPixelFormatAttribute attributes[] = {
        NSOpenGLPFAAccelerated, NSOpenGLPFADoubleBuffer, NSOpenGLPFAColorSize, 24, 0
    };
    return [[NSOpenGLPixelFormat alloc] initWithAttributes:attributes];
}
static BOOL mirrorRendererAvailable(NSString *renderer) {
    if ([renderer isEqual:@"Metal"]) {
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        return device && [device newCommandQueue] != nil;
    }
    if ([renderer isEqual:@"OpenGL"]) {
        NSOpenGLPixelFormat *format = mirrorGLFormat();
        return format && [[NSOpenGLContext alloc] initWithFormat:format shareContext:nil] != nil;
    }
    return NO;
}
static NSString *mirrorMenuRenderer(void) {
    NSString *saved = [NSDictionary dictionaryWithContentsOfURL:mirrorRendererFile()][@"renderer"];
    if ([saved isEqual:@"OpenGL"] || [saved isEqual:@"Metal"]) return saved;
    return mirrorRendererAvailable(@"Metal") ? @"Metal" : @"OpenGL";
}
