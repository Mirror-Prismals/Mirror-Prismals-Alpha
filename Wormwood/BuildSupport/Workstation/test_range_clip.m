// Offscreen pixel regression for the same clip used by the native range view.
#import "../../Render/WorkstationRangeClip.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

static void check(id clip, CGRect expected, int shape, BOOL accepted) {
    unsigned char pixels[100 * 100 * 4] = {0};
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef context = CGBitmapContextCreate(pixels, 100, 100, 8, 400, space,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    assert(context);
    CGContextSetShouldAntialias(context, false);
    CGContextSaveGState(context);
    assert(WWWorkstationClipRange(context, clip) == accepted);
    CGContextSetRGBFillColor(context, 1., 1., 1., 1.);
    CGContextSetRGBStrokeColor(context, 1., 1., 1., 1.);
    if (shape == 0) {
        CGContextFillRect(context, CGRectMake(0., 0., 100., 100.));
    } else if (shape == 1) {
        // A wide CC glow/fade curve crosses all panel boundaries.
        CGContextSetLineWidth(context, 28.);
        CGContextMoveToPoint(context, -20., 5.);
        CGContextAddCurveToPoint(context, 10., 120., 90., -20., 120., 95.);
        CGContextStrokePath(context);
    } else {
        // Fade handles straddle the visible edge, including their top overhang.
        CGContextFillRect(context, CGRectMake(12., 7., 20., 20.));
        CGContextFillRect(context, CGRectMake(70., 77., 20., 20.));
    }
    CGContextRestoreGState(context);
    unsigned int visible = 0;
    for (int y = 0; y < 100; ++y) for (int x = 0; x < 100; ++x) {
        if (!pixels[(y * 100 + x) * 4 + 3]) continue;
        if (!CGRectContainsPoint(expected, CGPointMake(x + .5, 100. - y - .5))) {
            fprintf(stderr, "pixel (%d,%d), shape %d, clip %s\n", x, y, shape, [[clip description] UTF8String]);
            abort();
        }
        ++visible;
    }
    if (!CGRectIsEmpty(expected)) assert(visible > 0);
    else assert(visible == 0);
    CGContextRelease(context);
}
int main(void) { @autoreleasepool {
    NSArray *open = @[@20., @15., @60., @70.];
    CGRect exposed = CGRectMake(20., 15., 60., 70.);
    for (int shape = 0; shape < 3; ++shape) check(open, exposed, shape, YES);
    check(@[@40., @30., @20., @25.], CGRectMake(40., 30., 20., 25.), 0, YES);
    check(@[@20., @15., @0., @0.], CGRectZero, 0, YES);
    check(nil, CGRectMake(0., 0., 100., 100.), 0, YES);
    check(@[@0., @0., @(-1.), @2.], CGRectZero, 0, NO);
    check(@[@0., @0., @1.], CGRectZero, 0, NO);
    check(@[@0., @0., @"bad", @2.], CGRectZero, 0, NO);
    check(@[@0., @0., @(NAN), @2.], CGRectZero, 0, NO);
    puts("10 native offscreen clip checks passed (fade/CC strokes, handles, selection, motion, empty and invalid clips).");
} return 0; }
