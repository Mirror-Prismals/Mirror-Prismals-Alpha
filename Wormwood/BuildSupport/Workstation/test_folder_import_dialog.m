// Native chooser configuration regression; no window or file selection is shown.
// clang -fobjc-arc -framework Cocoa test_folder_import_dialog.m -o /tmp/folder-dialog-test
#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>
#import "../../Workstation/AudioImportDialog.m"
@interface NSOpenPanel (WWFolderImportTest)
- (void)ww_testBegin:(void (^)(NSModalResponse))completion;
@end
@implementation NSOpenPanel (WWFolderImportTest)
- (void)ww_testBegin:(void (^)(NSModalResponse))completion { (void)completion; }
@end
int main(void) { @autoreleasepool {
    [NSApplication sharedApplication];
    method_exchangeImplementations(class_getInstanceMethod(NSOpenPanel.class,@selector(beginWithCompletionHandler:)),
        class_getInstanceMethod(NSOpenPanel.class,@selector(ww_testBegin:)));
    NSCAssert(ww_audio_import_open(2)==0,@"Chooser did not open");
    NSCAssert(WWAudioChooser.canChooseFiles&&!WWAudioChooser.canChooseDirectories,@"Default file mode");
    NSPopUpButton *mode=(NSPopUpButton *)WWAudioChooser.accessoryView;
    NSCAssert(mode.numberOfItems==2&&WWAudioChooser.accessoryViewDisclosed,@"Folder option must be visible");
    [mode selectItemAtIndex:1]; [NSApp sendAction:mode.action to:mode.target from:mode];
    NSCAssert(!WWAudioChooser.canChooseFiles&&WWAudioChooser.canChooseDirectories,@"Folder mode flags");
    NSCAssert(WWAudioChooser.allowedFileTypes==nil,@"Folders cannot be filtered as audio files");
    NSCAssert([WWAudioChooser.prompt isEqualToString:@"Import Folder"],@"Folder prompt");
    [mode selectItemAtIndex:0]; [NSApp sendAction:mode.action to:mode.target from:mode];
    NSCAssert(WWAudioChooser.canChooseFiles&&!WWAudioChooser.canChooseDirectories,@"Restore files mode");
    NSCAssert([WWAudioChooser.allowedFileTypes containsObject:@"wav"]&&[WWAudioChooser.allowedFileTypes containsObject:@"clap"],@"Restore file types");
    ww_audio_import_close();
    puts("Native Import Files / Import Folder mode checks passed; no chooser displayed.");
} }
