#pragma once
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#include <math.h>

// Native overlays have no access to the compositor depth buffer. Apply the
// exposed timeline clip before any fade stroke, handle, CC glow or selection.
// Missing clips preserve legacy/fitted callers; invalid clips fail closed.
static inline BOOL WWWorkstationClipRange(CGContextRef context, id value) {
    if (!value) return YES;
    BOOL valid = [value isKindOfClass:NSArray.class] && [value count] == 4;
    double v[4] = {0., 0., 0., 0.};
    for (NSUInteger i = 0; valid && i < 4; ++i) {
        id n = value[i];
        valid = [n isKindOfClass:NSNumber.class];
        if (valid) { v[i] = [n doubleValue]; valid = isfinite(v[i]) && fabs(v[i]) <= 32768.; }
    }
    valid = valid && v[2] >= 0. && v[3] >= 0.;
    CGContextClipToRect(context, valid ? CGRectMake(v[0], v[1], v[2], v[3]) : CGRectZero);
    return valid;
}
