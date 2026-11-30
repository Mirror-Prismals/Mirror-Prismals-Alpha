#import "MenuRenderer.h"
#include <stdio.h>
#include <errno.h>

static NSAlert *message(NSString *title, NSString *detail) {
    NSAlert *alert=[NSAlert new]; alert.messageText=title; alert.informativeText=detail; return alert;
}
static BOOL saveRenderer(NSString *renderer,NSError **error) {
    NSURL *file=mirrorRendererFile();
    if (![NSFileManager.defaultManager createDirectoryAtURL:file.URLByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:error]) return NO;
    NSData *data=[NSPropertyListSerialization dataWithPropertyList:@{@"renderer":renderer} format:NSPropertyListXMLFormat_v1_0 options:0 error:error];
    return data && [data writeToURL:file options:NSDataWritingAtomic error:error];
}
static NSError *installError(NSString *text) {
    return [NSError errorWithDomain:@"MirrorInstaller" code:1 userInfo:@{NSLocalizedDescriptionKey:text}];
}
static BOOL stageInstall(NSURL *source, NSURL *destination,NSError **error) {
    NSArray *items=@[@"Mirror.app",@"Mirror Launcher.app",@"Mirror Mod Packages"];
    NSFileManager *fm=NSFileManager.defaultManager;
    NSURL *parent=destination.URLByDeletingLastPathComponent;
    if (![fm createDirectoryAtURL:parent withIntermediateDirectories:YES attributes:nil error:error]) return NO;
    BOOL replacing=[fm fileExistsAtPath:destination.path];
    if (replacing) {
        NSSet *known=[NSSet setWithArray:[items arrayByAddingObjectsFromArray:@[@".mirror-install",@".DS_Store"]]];
        NSArray *old=[fm contentsOfDirectoryAtPath:destination.path error:error];
        if (!old) return NO;
        NSString *marker=[NSString stringWithContentsOfURL:[destination URLByAppendingPathComponent:@".mirror-install"] encoding:NSUTF8StringEncoding error:NULL];
        if (![marker isEqual:@"org.salamander.mirror.installer.v1"] || ![[NSSet setWithArray:old] isSubsetOfSet:known]) {
            *error=installError(@"The destination contains files not managed by Mirror Installer. Choose Use in place or move that folder first.");
            return NO;
        }
    }
    NSURL *staging=[parent URLByAppendingPathComponent:[@".mirror-install-" stringByAppendingString:NSUUID.UUID.UUIDString]];
    if (![fm createDirectoryAtURL:staging withIntermediateDirectories:NO attributes:nil error:error]) return NO;
    BOOL installed=NO;
    @try {
        for (NSString *name in items) if (![fm copyItemAtURL:[source URLByAppendingPathComponent:name] toURL:[staging URLByAppendingPathComponent:name] error:error]) return NO;
        // The install catalog is a source folder, not the player's active Mods
        // folder. Keep additional packages the player has placed alongside it.
        if (replacing) {
            NSURL *oldCatalog=[destination URLByAppendingPathComponent:@"Mirror Mod Packages"];
            NSURL *catalog=[staging URLByAppendingPathComponent:@"Mirror Mod Packages"];
            if ([fm fileExistsAtPath:oldCatalog.path]) {
                NSArray *entries=[fm contentsOfDirectoryAtURL:oldCatalog includingPropertiesForKeys:nil options:0 error:error];
                if (!entries) return NO;
                for (NSURL *entry in entries) {
                    NSURL *new=[catalog URLByAppendingPathComponent:entry.lastPathComponent];
                    if (![fm fileExistsAtPath:new.path] && ![fm copyItemAtURL:entry toURL:new error:error]) return NO;
                }
            }
        }
        if (![[@"org.salamander.mirror.installer.v1" dataUsingEncoding:NSUTF8StringEncoding] writeToURL:[staging URLByAppendingPathComponent:@".mirror-install"] options:NSDataWritingAtomic error:error]) return NO;
        if (renamex_np(staging.fileSystemRepresentation,destination.fileSystemRepresentation,replacing?RENAME_SWAP:RENAME_EXCL)!=0) {
            *error=[NSError errorWithDomain:NSPOSIXErrorDomain code:errno userInfo:nil]; return NO;
        }
        installed=YES;
    } @finally {
        if (!installed || replacing) [fm removeItemAtURL:staging error:NULL];
    }
    return installed;
}
int main(void) { @autoreleasepool {
    [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular]; [NSApp activateIgnoringOtherApps:YES];
    NSMutableArray<NSString *> *available=[NSMutableArray new];
    for (NSString *backend in @[@"Metal",@"OpenGL"]) if (mirrorRendererAvailable(backend)) [available addObject:backend];
    if (!available.count) { [message(@"No supported menu renderer",@"Mirror requires a working Metal device or an accelerated OpenGL context.") runModal]; return 1; }
    NSAlert *setup=message(@"Set up Mirror",@"Choose the graphics API for the launcher and title screen. Install copies Mirror and its launcher into your Applications folder.");
    NSPopUpButton *choices=[[NSPopUpButton alloc] initWithFrame:NSMakeRect(0,0,230,28) pullsDown:NO];
    [choices addItemsWithTitles:available]; [choices selectItemWithTitle:mirrorMenuRenderer()]; setup.accessoryView=choices;
    NSURL *source=NSBundle.mainBundle.bundleURL.URLByDeletingLastPathComponent;
    NSURL *dest=[[[NSFileManager.defaultManager URLsForDirectory:NSApplicationDirectory inDomains:NSUserDomainMask].firstObject URLByAppendingPathComponent:@"Mirror" isDirectory:YES] URLByStandardizingPath];
    BOOL existing=[NSFileManager.defaultManager fileExistsAtPath:dest.path];
    [setup addButtonWithTitle:existing?@"Update installation":@"Install"]; [setup addButtonWithTitle:@"Use in place"]; [setup addButtonWithTitle:@"Cancel"];
    NSModalResponse response=[setup runModal]; if (response==NSAlertThirdButtonReturn) return 0;
    NSError *error=nil;
    if (response==NSAlertFirstButtonReturn && ![source.path isEqual:dest.path] && !stageInstall(source,dest,&error)) {
        [message(@"Installation failed",error.localizedDescription) runModal]; return 1;
    }
    if (!saveRenderer(choices.titleOfSelectedItem,&error)) { [message(@"Could not save graphics selection",error.localizedDescription) runModal]; return 1; }
    NSString *dir=(response==NSAlertFirstButtonReturn?dest:source).path.stringByAbbreviatingWithTildeInPath;
    [message(@"Mirror is ready",[NSString stringWithFormat:@"Open Mirror or Mirror Launcher in %@.",dir]) runModal];
    return 0;
}}
