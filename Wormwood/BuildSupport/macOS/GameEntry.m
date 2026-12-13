// Mirror.app enters the game directly. Its companion passes only an instance ID.
#import <Cocoa/Cocoa.h>
#include <sys/file.h>
#include <fcntl.h>
#include <unistd.h>
static NSString *support(void) {
    return [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support/MirrorPrismals"];
}
static NSString *engine(void) {
    return [NSBundle.mainBundle.bundlePath stringByAppendingPathComponent:@"Contents/MacOS/wormwood-engine"];
}
static NSString *assets(void) {
    return [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"EngineAssets"];
}
static BOOL validID(NSString *s) {
    NSCharacterSet *bad=[[NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyz0123456789-_"] invertedSet];
    return s.length>0 && s.length<=64 && [s rangeOfCharacterFromSet:bad].location==NSNotFound;
}
static NSDictionary *environment(NSString *instance, NSString *output) {
    NSMutableDictionary *env=[NSProcessInfo.processInfo.environment mutableCopy];
    for (NSString *key in @[@"MIRROR_MODS",@"WORMWOOD_USER_ROOT",@"WORMWOOD_THEME",@"WORMWOOD_FULLSCREEN",@"WORMWOOD_SETTINGS_DIRECTORY",@"WORMWOOD_SETTINGS_PATH",@"WORMWOOD_STOP_FILE",@"WORMWOOD_WORKSTATION_PROJECT"]) [env removeObjectForKey:key];
    env[@"MIRROR_INSTANCE_ID"]=instance;
    env[@"WORMWOOD_ASSET_ROOT"]=assets(); env[@"WORMWOOD_OUTPUT_ROOT"]=output;
    env[@"MIRROR_MOD_PATH"]=[NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support/Mirror/Mods"];
    env[@"WORMWOOD_LAUNCH_STARTED_MS"]=[NSString stringWithFormat:@"%.3f",NSDate.date.timeIntervalSince1970*1000.];
    env[@"WORMWOOD_GAME_WINDOW"]=@"1"; env[@"WORMWOOD_WORKSTATION_RETINA"]=@"0";
    env[@"WORMWOOD_WORKSTATION_REFERENCE_OPTICS"]=@"0"; env[@"WORMWOOD_PERFORMANCE"]=@"0";
    if (![instance isEqual:@"default"]) {
        NSString *root=[[support() stringByAppendingPathComponent:@"Instances"] stringByAppendingPathComponent:instance];
        env[@"WORMWOOD_SETTINGS_DIRECTORY"]=root;
        env[@"WORMWOOD_SETTINGS_PATH"]=[root stringByAppendingPathComponent:@"workstation-settings.json"];
    }
    return env;
}
static NSDictionary *description(NSArray *args,NSDictionary *env) {
    NSMutableDictionary *config=[NSMutableDictionary new];
    for (NSString *key in @[@"MIRROR_INSTANCE_ID",@"MIRROR_MOD_PATH",@"WORMWOOD_ASSET_ROOT",@"WORMWOOD_OUTPUT_ROOT",@"WORMWOOD_SETTINGS_DIRECTORY",@"WORMWOOD_SETTINGS_PATH",@"WORMWOOD_GAME_WINDOW",@"WORMWOOD_WORKSTATION_RETINA",@"WORMWOOD_WORKSTATION_REFERENCE_OPTICS",@"WORMWOOD_PERFORMANCE"]) if (env[key]) config[key]=env[key];
    NSData *build=[NSData dataWithContentsOfFile:[NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"build-info.json"]];
    id info=build?[NSJSONSerialization JSONObjectWithData:build options:0 error:NULL]:nil;
    NSString *instance=[support() stringByAppendingPathComponent:[@"Instances" stringByAppendingPathComponent:env[@"MIRROR_INSTANCE_ID"]]];
    return @{@"arguments":args,@"engine":engine(),@"configuration":config,@"user_root":[support() stringByAppendingPathComponent:@"USER"],
             @"settings_path":env[@"WORMWOOD_SETTINGS_PATH"] ?: [support() stringByAppendingPathComponent:@"workstation-settings.json"],
             @"mod_selection_path":[instance stringByAppendingPathComponent:@"instance.json"],@"build":info ?: @{}};
}
static int alert(NSString *message,NSString *directory) {
    [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp activateIgnoringOtherApps:YES]; NSAlert *a=[NSAlert new];
    a.messageText=@"Mirror"; a.informativeText=message;
    [a addButtonWithTitle:@"Close"]; if (directory) [a addButtonWithTitle:@"Open Diagnostics"];
    if ([a runModal]==NSAlertSecondButtonReturn && directory) [NSWorkspace.sharedWorkspace openURL:[NSURL fileURLWithPath:directory]];
    return 1;
}
int main(int argc,char **argv) { @autoreleasepool {
    NSString *instance=@"default";
    if (argc==3 && !strcmp(argv[1],"--instance")) instance=[NSString stringWithUTF8String:argv[2]];
    if (!validID(instance)) return alert(@"Invalid instance ID.",nil);
    NSString *output=[support() stringByAppendingPathComponent:@"Diagnostics"];
    if (![instance isEqual:@"default"]) output=[output stringByAppendingPathComponent:instance];
    NSArray *args=@[@"--new-session",@"WebGPU"];
    NSDictionary *env=environment(instance,output);
    NSData *report=[NSJSONSerialization dataWithJSONObject:description(args,env) options:NSJSONWritingPrettyPrinted error:NULL];
    if (argc==2 && !strcmp(argv[1],"--inspect-launch")) {
        [NSFileHandle.fileHandleWithStandardOutput writeData:report]; return 0;
    }
    if (argc==3 && !strcmp(argv[1],"--verify-bundle")) {
        setenv("WORMWOOD_ASSET_ROOT",assets().fileSystemRepresentation,1);
        setenv("WORMWOOD_OUTPUT_ROOT",output.fileSystemRepresentation,1);
        execl(engine().fileSystemRepresentation,"wormwood","--workshop","cloth_sphere",argv[2],"--frames","8",NULL);
        return 1;
    }
    NSError *error=nil;
    if (![NSFileManager.defaultManager createDirectoryAtPath:output withIntermediateDirectories:YES attributes:nil error:&error]) return alert(error.localizedDescription,nil);
    NSString *lock=[output stringByAppendingPathComponent:@"game.lock"];
    int fd=open(lock.fileSystemRepresentation,O_RDWR|O_CREAT|O_CLOEXEC,0600);
    if (fd<0) return alert(@"Could not open the instance lock.",output);
    if (flock(fd,LOCK_EX|LOCK_NB)!=0) return alert(@"This instance is already open.",nil);
    NSString *log=[output stringByAppendingPathComponent:@"session.log"];
    if (![NSData.data writeToFile:log options:NSDataWritingAtomic error:&error] ||
        ![report writeToFile:[output stringByAppendingPathComponent:@"launch.json"] options:NSDataWritingAtomic error:&error]) return alert(error.localizedDescription,output);
    NSFileHandle *handle=[NSFileHandle fileHandleForWritingAtPath:log]; if (!handle) return alert(@"Could not open the session log.",output);
    NSTask *task=[NSTask new]; task.executableURL=[NSURL fileURLWithPath:engine()]; task.arguments=args;
    task.environment=env; task.currentDirectoryURL=[NSURL fileURLWithPath:output isDirectory:YES];
    task.standardOutput=handle; task.standardError=handle;
    if (![task launchAndReturnError:&error]) return alert(error.localizedDescription,output);
    [task waitUntilExit]; [handle closeFile];
    if (task.terminationStatus!=0) return alert([NSString stringWithFormat:@"The game exited with status %d. See session.log for details.",task.terminationStatus],output);
    return 0;
}}
