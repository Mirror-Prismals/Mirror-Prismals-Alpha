#import "MirrorStorage.h"
int main(void) { @autoreleasepool {
    NSString *sibling=[NSBundle.mainBundle.bundlePath.stringByDeletingLastPathComponent stringByAppendingPathComponent:@"Mirror.app/Contents"];
    NSString *assets=[sibling stringByAppendingPathComponent:@"Resources/EngineAssets"];
    NSString *engine=[sibling stringByAppendingPathComponent:@"MacOS/wormwood-engine"];
    NSMutableDictionary *env=[NSProcessInfo.processInfo.environment mutableCopy];
    NSDictionary *selection=mirrorChooseStorage(YES);
    if(!selection) return 0;
    mirrorSetStorage(env,selection[@"path"],@"default");
    env[@"WORMWOOD_ASSET_ROOT"]=assets;
    env[@"MIRROR_MOD_PATH"]=[NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support/Mirror/Mods"];
    [env removeObjectForKey:@"MIRROR_MODS"]; [env removeObjectForKey:@"MIRROR_INSTANCE_ID"];
    NSTask *task=[NSTask new]; task.executableURL=[NSURL fileURLWithPath:engine]; task.environment=env; task.arguments=@[@"--instance-launcher"];
    NSError *error=nil;
    if ([task launchAndReturnError:&error]) { [task waitUntilExit]; if (task.terminationStatus==0) return 0; }
    [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular]; [NSApp activateIgnoringOtherApps:YES];
    NSAlert *a=[NSAlert new]; a.messageText=@"Mirror Launcher could not open";
    a.informativeText=error ? [@"Keep Mirror.app beside Mirror Launcher.app. " stringByAppendingString:error.localizedDescription] :
        @"Run Mirror Installer to choose a supported menu graphics API.";
    [a runModal]; return 1;
}}
