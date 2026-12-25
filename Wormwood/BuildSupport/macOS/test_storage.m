#import "MirrorStorage.h"

int main(void) { @autoreleasepool {
    NSFileManager *fm=NSFileManager.defaultManager;
    NSURL *temp=[[NSURL fileURLWithPath:NSTemporaryDirectory() isDirectory:YES] URLByAppendingPathComponent:NSUUID.UUID.UUIDString isDirectory:YES];
    NSCAssert([fm createDirectoryAtURL:temp withIntermediateDirectories:NO attributes:nil error:nil],@"temporary folder");
    @try {
        NSURL *dir=[temp URLByAppendingPathComponent:@"Music Library" isDirectory:YES];
        NSString *error=nil;
        NSCAssert([fm createDirectoryAtURL:dir withIntermediateDirectories:NO attributes:nil error:nil],@"test library");
        NSDictionary *saved=mirrorPortable(dir,nil,&error);
        NSCAssert(saved,@"create library: %@",error);
        NSCAssert(!mirrorPortable(temp,nil,&error),@"reject unrelated non-empty folder");
        NSCAssert(![fm fileExistsAtPath:[temp URLByAppendingPathComponent:mirrorMarker].path],@"no modification");
        NSURL *prefs=[temp URLByAppendingPathComponent:@"test.plist"];
        NSCAssert([saved writeToURL:prefs error:nil],@"remember library");
        saved=[NSDictionary dictionaryWithContentsOfURL:prefs];
        NSCAssert([mirrorRestore(saved,&error)[@"id"] isEqual:saved[@"id"]],@"restore: %@",error);
        NSMutableDictionary *env=[NSMutableDictionary dictionary];
        NSString *root=saved[@"path"];
        mirrorSetStorage(env,root,@"default");
        NSCAssert([env[@"WORMWOOD_USER_ROOT"] isEqual:[root stringByAppendingPathComponent:@"USER"]],@"library");
        NSCAssert([env[@"WORMWOOD_SETTINGS_DIRECTORY"] isEqual:root],@"default preferences");
        mirrorSetStorage(env,root,@"studio");
        NSCAssert([env[@"WORMWOOD_SETTINGS_PATH"] isEqual:[root stringByAppendingPathComponent:@"Instances/studio/workstation-settings.json"]],@"named preferences");
        mirrorSetStorage(env,nil,@"default");
        NSCAssert(!env.count && [mirrorRestore(mirrorStandard(),&error) isEqual:mirrorStandard()],@"standard ignores portable overrides");
        NSURL *moved=[temp URLByAppendingPathComponent:@"Renamed" isDirectory:YES];
        NSCAssert([fm moveItemAtURL:dir toURL:moved error:nil],@"rename");
        NSDictionary *reopened=mirrorPortable(moved,nil,&error);
        NSCAssert([reopened[@"id"] isEqual:saved[@"id"]],@"reselect on another Mac");
        NSCAssert([fm removeItemAtURL:moved error:nil],@"simulate unavailable drive");
        NSCAssert(!mirrorRestore(reopened,&error) && ![fm fileExistsAtPath:moved.path],@"no automatic recreation");
        NSCAssert([fm createDirectoryAtURL:moved withIntermediateDirectories:NO attributes:nil error:nil],@"replacement");
        NSCAssert(!mirrorRestore(reopened,&error) && ![fm contentsOfDirectoryAtPath:moved.path error:nil].count,@"never adopt a different drive");
        puts("Standard and portable storage checks passed");
    } @finally { [fm removeItemAtURL:temp error:nil]; }
    return 0;
}}
