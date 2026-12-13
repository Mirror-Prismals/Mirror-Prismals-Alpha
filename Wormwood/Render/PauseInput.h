#import <Foundation/Foundation.h>

// C logical operators produce int. Box BOOL explicitly for JSON consumers.
static inline NSNumber *WWPauseTitleReturn(NSArray<NSString *> *arguments) {
    BOOL enabled = [arguments containsObject:@"--title"] || [arguments containsObject:@"--new-session"];
    return [NSNumber numberWithBool:enabled];
}

// C comparison expressions box as NSNumber integers in Objective-C. The shared
// Rust input protocol requires JSON booleans, including for false/no-repeat.
static inline NSDictionary *WWPauseKeyPacket(NSString *key, BOOL modified, BOOL repeated) {
    return @{@"type":@"key", @"key":key,
             @"modified":[NSNumber numberWithBool:modified],
             @"repeat":[NSNumber numberWithBool:repeated]};
}
