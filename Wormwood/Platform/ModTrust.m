// The permission belongs to this macOS account. It never travels in an
// instance, a portable library, a project, or any mod's metadata.
#import <Cocoa/Cocoa.h>
#import <CommonCrypto/CommonDigest.h>
#include <errno.h>
#include <unistd.h>

static CFStringRef const domain = CFSTR("org.mirror-prismals.Mirror.NativeMods");
static CFStringRef const key = CFSTR("AllowUnofficialNativeMods");

int ww_custom_native_mods(void) {
    CFPropertyListRef value = CFPreferencesCopyValue(key, domain, kCFPreferencesCurrentUser,
                                                      kCFPreferencesCurrentHost);
    int allowed = value == kCFBooleanTrue;
    if (value) CFRelease(value);
    return allowed;
}

int ww_set_custom_native_mods(int allowed) {
    CFPreferencesSetValue(key, allowed ? kCFBooleanTrue : kCFBooleanFalse, domain,
                          kCFPreferencesCurrentUser, kCFPreferencesCurrentHost);
    return CFPreferencesSynchronize(domain, kCFPreferencesCurrentUser, kCFPreferencesCurrentHost);
}

// The caller opens a regular file and retains ownership of its descriptor.
int ww_mod_digest(int fd, unsigned char digest[CC_SHA256_DIGEST_LENGTH]) {
    unsigned char buffer[32768];
    CC_SHA256_CTX ctx;
    if (!CC_SHA256_Init(&ctx)) return 0;
    for (;;) {
        ssize_t count = read(fd, buffer, sizeof(buffer));
        if (count < 0 && errno == EINTR) continue;
        if (count < 0) return 0;
        if (count == 0) return CC_SHA256_Final(digest, &ctx);
        if (!CC_SHA256_Update(&ctx, buffer, (CC_LONG)count)) return 0;
    }
}

int ww_confirm_custom_native_mods(void) {
    if (!NSThread.isMainThread || !NSApp) return 0;
    NSAlert *alert = [[NSAlert alloc] init];
    alert.alertStyle = NSAlertStyleWarning;
    alert.messageText = @"Allow unofficial native mods?";
    alert.informativeText = @"This lets all Mirror instances on this Mac run unverified code with your access to files and devices. It includes modified packages, dependencies and existing selections. Only turn this on for mods you wrote or trust. You can turn it off in Manage mods. Restart Mirror for changes to affect running games.";
    [alert addButtonWithTitle:@"Keep Blocked"];
    [alert addButtonWithTitle:@"Allow Unofficial Mods"];
    return [alert runModal] == NSAlertSecondButtonReturn;
}
