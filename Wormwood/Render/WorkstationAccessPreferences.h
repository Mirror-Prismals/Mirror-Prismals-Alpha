// The explanation is distinct from macOS privacy grants. Never treat this
// acknowledgement as proof that microphone or file access is still allowed.
#import <Foundation/Foundation.h>
static NSString *const workstationAccessExplained = @"workstationAccessExplainedV1";
static inline BOOL ww_access_explanation_accepted(NSUserDefaults *defaults) {
    return [defaults boolForKey:workstationAccessExplained];
}
static inline void ww_access_explanation_accept(NSUserDefaults *defaults) {
    [defaults setBool:YES forKey:workstationAccessExplained];
}
