#import <Foundation/Foundation.h>
#import "../../Render/WorkstationAccessPreferences.h"
int main(void) { @autoreleasepool {
    NSString *suite=[@"net.prismals.mirror.access-test." stringByAppendingString:NSUUID.UUID.UUIDString];
    NSUserDefaults *first=[[NSUserDefaults alloc] initWithSuiteName:suite];
    NSCAssert(!ww_access_explanation_accepted(first), @"First opening needs an explanation");
    // Dismissing the explanation does not call accept and must not grant access.
    NSCAssert(!ww_access_explanation_accepted(first), @"Not now remains undecided");
    ww_access_explanation_accept(first);
    [first synchronize];
    NSUserDefaults *next=[[NSUserDefaults alloc] initWithSuiteName:suite];
    NSCAssert(ww_access_explanation_accepted(next), @"Accepted explanation persists across launches");
    [next removePersistentDomainForName:suite];
    puts("Workstation access explanation persistence passed");
 } return 0; }
