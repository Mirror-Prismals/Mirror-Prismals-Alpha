// Both Finder entry points select storage before any profile, theme or sample
// scan. Only the choice and diagnostics live on this Mac in portable mode.
// Never copy the user's library or infer a missing drive from a path alone.
#pragma once
#import <Cocoa/Cocoa.h>

static NSString *mirrorLocalSupport(void) {
    return [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support/MirrorPrismals"];
}
static NSString *const mirrorMarker=@".mirror-library.plist";
static NSDictionary *mirrorStandard(void) { return @{@"mode":@"standard"}; }

static BOOL mirrorPrepare(NSURL *root, NSString *expectedID, NSString **libraryID, NSString **problem) {
    NSFileManager *fm=NSFileManager.defaultManager;
    BOOL dir=NO;
    if(!root.isFileURL || ![fm fileExistsAtPath:root.path isDirectory:&dir] || !dir) {
        *problem=@"Your portable folder is unavailable. Reconnect the drive or choose a storage location.";
        return NO;
    }
    NSURL *marker=[root URLByAppendingPathComponent:mirrorMarker];
    id identity=[NSDictionary dictionaryWithContentsOfURL:marker][@"id"];
    BOOL valid=[identity isKindOfClass:NSString.class] && [[NSUUID alloc] initWithUUIDString:identity]!=nil;
    NSError *error=nil;
    if(expectedID && (!valid || ![identity isEqual:expectedID])) {
        *problem=@"The selected library could not be identified. Reconnect it or choose its folder again.";
        return NO;
    }
    if(!valid) {
        NSArray *files=[fm contentsOfDirectoryAtPath:root.path error:&error];
        if(!files) { *problem=error.localizedDescription; return NO; }
        for(NSString *name in files) if(![name isEqual:@".DS_Store"]) {
            *problem=@"Choose an empty folder or an existing Mirror portable folder. You can use New Folder in the chooser.";
            return NO;
        }
        identity=NSUUID.UUID.UUIDString;
        NSData *data=[NSPropertyListSerialization dataWithPropertyList:@{@"id":identity} format:NSPropertyListBinaryFormat_v1_0 options:0 error:&error];
        if(![data writeToURL:marker options:NSDataWritingWithoutOverwriting error:&error]){
            *problem=error.localizedDescription; return NO;
        }
    }
    for(NSString *name in @[@"USER",@"Instances",@"Projects"]) {
        NSURL *child=[root URLByAppendingPathComponent:name isDirectory:YES];
        if(![fm fileExistsAtPath:child.path] &&
           ![fm createDirectoryAtURL:child withIntermediateDirectories:NO attributes:nil error:&error]) {
            *problem=error.localizedDescription; return NO;
        }
        if(![fm fileExistsAtPath:child.path isDirectory:&dir] || !dir ||
           ![child.URLByResolvingSymlinksInPath.path isEqual:child.path] ||
           ![fm isWritableFileAtPath:child.path]){
            *problem=@"Mirror needs writable USER, Instances and Projects folders inside the portable folder.";
            return NO;
        }
    }
    if(![fm isWritableFileAtPath:root.path]) { *problem=@"This portable folder is read-only."; return NO; }
    *libraryID=identity;
    return YES;
}

static NSDictionary *mirrorPortable(NSURL *url, NSString *expectedID, NSString **problem) {
    NSURL *root=url.URLByResolvingSymlinksInPath;
    NSString *identity=nil;
    if(!mirrorPrepare(root,expectedID,&identity,problem)) return nil;
    NSError *error=nil;
    NSData *bookmark=[root bookmarkDataWithOptions:0 includingResourceValuesForKeys:nil relativeToURL:nil error:&error];
    if(!bookmark) { *problem=error.localizedDescription; return nil; }
    return @{@"mode":@"portable",@"path":root.path,@"id":identity,@"bookmark":bookmark};
}

// The bookmark follows a renamed volume. A second Mac can pick the same
// folder explicitly. Never initialize a replacement during automatic restore.
static NSDictionary *mirrorRestore(NSDictionary *saved, NSString **problem) {
    if([saved isEqual:mirrorStandard()]) return saved;
    if(![saved[@"bookmark"] isKindOfClass:NSData.class] || ![saved[@"id"] isKindOfClass:NSString.class]) {
        *problem=@"Choose a storage location again."; return nil;
    }
    NSURL *url=[NSURL URLByResolvingBookmarkData:saved[@"bookmark"]
        options:NSURLBookmarkResolutionWithoutUI|NSURLBookmarkResolutionWithoutMounting
        relativeToURL:nil bookmarkDataIsStale:NULL error:nil];
    return mirrorPortable(url,saved[@"id"],problem);
}

static void mirrorSetStorage(NSMutableDictionary *env, NSString *root, NSString *instance) {
    for(NSString *key in @[@"MIRROR_PORTABLE_ROOT",@"WORMWOOD_USER_ROOT",@"WORMWOOD_SETTINGS_DIRECTORY",@"WORMWOOD_SETTINGS_PATH"])
        [env removeObjectForKey:key];
    if(root) {
        env[@"MIRROR_PORTABLE_ROOT"]=root;
        env[@"WORMWOOD_USER_ROOT"]=[root stringByAppendingPathComponent:@"USER"];
    }
    NSString *settings=root;
    if(![instance isEqual:@"default"])
        settings=[[(root ?: mirrorLocalSupport()) stringByAppendingPathComponent:@"Instances"] stringByAppendingPathComponent:instance];
    if(settings) {
        env[@"WORMWOOD_SETTINGS_DIRECTORY"]=settings;
        env[@"WORMWOOD_SETTINGS_PATH"]=[settings stringByAppendingPathComponent:@"workstation-settings.json"];
    }
}

static NSURL *mirrorPreference(void) {
    return [NSURL fileURLWithPath:[mirrorLocalSupport() stringByAppendingPathComponent:@"storage.plist"]];
}
static NSDictionary *mirrorChooseStorage(BOOL allowOverride) {
    NSURL *file=mirrorPreference();
    NSDictionary *saved=[NSDictionary dictionaryWithContentsOfURL:file];
    NSString *problem=nil;
    BOOL prompt=allowOverride && ([NSEvent modifierFlags]&NSEventModifierFlagOption)!=0;
    NSDictionary *choice=saved && !prompt ? mirrorRestore(saved,&problem) : nil;
    if(choice && [choice isEqual:saved]) return choice;
    for(;;) {
        if(!choice) {
            [NSApplication sharedApplication];
            [NSApp activateIgnoringOtherApps:YES];
            NSAlert *a=[NSAlert new];
            a.messageText=problem ? @"Check Mirror storage" : @"Where should Mirror keep your work?";
            NSString *details=@"Standard keeps your library, sessions and settings in Application Support on this Mac. No Documents access is required.\n\nPortable uses an empty folder or an existing Mirror library, including on an external drive. Switching leaves your existing files in place.\n\nHold Option while opening Mirror to change this later.";
            a.informativeText=problem ? [NSString stringWithFormat:@"%@\n\n%@",problem,details] : details;
            [a addButtonWithTitle:@"Standard"];
            [a addButtonWithTitle:@"Portable…"];
            [a addButtonWithTitle:@"Quit"];
            if(problem) {
                // A missing drive must not silently switch the profile on Return.
                a.buttons.firstObject.keyEquivalent=@"";
                a.buttons.lastObject.keyEquivalent=@"\r";
            }
            NSModalResponse answer=[a runModal];
            if(answer==NSAlertFirstButtonReturn) choice=mirrorStandard();
            else if(answer==NSAlertSecondButtonReturn) {
                NSOpenPanel *panel=NSOpenPanel.openPanel;
                panel.title=@"Choose a Mirror portable folder";
                panel.prompt=@"Use Folder";
                panel.canChooseFiles=NO;
                panel.canChooseDirectories=YES;
                panel.canCreateDirectories=YES;
                panel.allowsMultipleSelection=NO;
                if([panel runModal]!=NSModalResponseOK) continue;
                choice=mirrorPortable(panel.URL,nil,&problem);
                if(!choice) continue;
            } else return nil;
        }
        NSError *error=nil;
        if([NSFileManager.defaultManager createDirectoryAtURL:file.URLByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:&error]
           && [choice writeToURL:file error:&error]) return choice;
        problem=error.localizedDescription;
        choice=nil;
    }
}
