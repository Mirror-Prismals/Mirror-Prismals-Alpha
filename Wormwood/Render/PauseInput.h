#import <Foundation/Foundation.h>

// C comparison expressions box as NSNumber integers in Objective-C. The shared
// Rust input protocol requires JSON booleans, including for false/no-repeat.
static inline NSDictionary *WWPauseKeyPacket(NSString *key, BOOL modified, BOOL repeated) {
    return @{@"type":@"key", @"key":key,
             @"modified":[NSNumber numberWithBool:modified],
             @"repeat":[NSNumber numberWithBool:repeated]};
}
