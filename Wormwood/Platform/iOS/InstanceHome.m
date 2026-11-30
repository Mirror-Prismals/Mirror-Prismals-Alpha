#import "InstanceHome.h"
#import "../../BuildSupport/iOS/SessionLimits.h"
#include <stdbool.h>
#include <limits.h>
#include <string.h>
extern bool ww_ios_create_world_session(const char *path);

NSURL *ww_ios_default_output(void) {
    NSURL *docs = [NSFileManager.defaultManager URLsForDirectory:NSDocumentDirectory inDomains:NSUserDomainMask].firstObject;
    return [docs URLByAppendingPathComponent:NSBundle.mainBundle.bundleIdentifier isDirectory:YES];
}
static NSURL *profilesDirectory(void) {
    return [ww_ios_default_output() URLByAppendingPathComponent:@"Instances" isDirectory:YES];
}
static NSString *currentId = @"default", *currentUser;
// The session thread is fully stopped before a new selection is published.
void ww_ios_select_instance(NSString *instance, NSURL *sessionUser) {
    @synchronized (WWInstanceHome.class) {
        currentId = [instance copy]; currentUser = [sessionUser.path copy];
    }
}
const char *ww_ios_instance_id(void) {
    static _Thread_local char value[65];
    @synchronized (WWInstanceHome.class) { strlcpy(value, currentId.UTF8String, sizeof(value)); }
    return value;
}
const char *ww_ios_instances_dir(void) {
    static _Thread_local char value[PATH_MAX];
    return [profilesDirectory().path getFileSystemRepresentation:value maxLength:sizeof(value)] ? value : NULL;
}
const char *ww_ios_session_user_root(void) {
    static _Thread_local char value[PATH_MAX];
    @synchronized (WWInstanceHome.class) {
        return [currentUser getFileSystemRepresentation:value maxLength:sizeof(value)] ? value : NULL;
    }
}

static NSURL *child(NSURL *base, NSString *name) { return [base URLByAppendingPathComponent:name]; }
static NSDictionary *readObject(NSURL *url) {
    NSData *data = [NSData dataWithContentsOfURL:url]; if (!data) return nil;
    id obj = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    return [obj isKindOfClass:NSDictionary.class] ? obj : nil;
}
static BOOL saveObject(NSDictionary *object, NSURL *url, NSError **error) {
    if (![NSFileManager.defaultManager createDirectoryAtURL:url.URLByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:error]) return NO;
    NSData *data = [NSJSONSerialization dataWithJSONObject:object options:NSJSONWritingPrettyPrinted error:error];
    return data && [data writeToURL:url options:NSDataWritingAtomic error:error];
}
static BOOL safeId(id value) {
    if (![value isKindOfClass:NSString.class] || ![value length] || [value length] > 64) return NO;
    NSCharacterSet *allowed = [NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyz0123456789-_"];
    return [value rangeOfCharacterFromSet:allowed.invertedSet].location == NSNotFound;
}
static BOOL validName(id value) {
    return [value isKindOfClass:NSString.class] && [value length] && [value length] <= 64 &&
        [value rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location == NSNotFound;
}
static BOOL validProfile(NSDictionary *item, NSString *identifier) {
    if (![item[@"schema_version"] isEqual:@1] || ![item[@"id"] isEqual:identifier] || !safeId(identifier) ||
        !validName(item[@"name"]) || ![item[@"enabled"] isKindOfClass:NSArray.class]) return NO;
    for (id mod in item[@"enabled"]) if (!safeId(mod)) return NO;
    return YES;
}
static NSArray<NSURL *> *children(NSURL *dir) {
    return [NSFileManager.defaultManager contentsOfDirectoryAtURL:dir includingPropertiesForKeys:nil options:NSDirectoryEnumerationSkipsHiddenFiles error:nil] ?: @[];
}
static NSArray *byName(NSArray *items) {
    return [items sortedArrayUsingComparator:^NSComparisonResult(NSDictionary *a, NSDictionary *b){
        return [a[@"name"] localizedCaseInsensitiveCompare:b[@"name"]];
    }];
}
static NSString *newId(void) { return NSUUID.UUID.UUIDString.lowercaseString; }
static NSString *const legacyId = @"previous";

@interface WWInstanceHome ()
@property(nonatomic,copy) WWMobileLaunch launch;
@property(nonatomic,strong) UIStackView *stack;
@property(nonatomic,strong) UIScrollView *scroll;
@property(nonatomic,copy) NSDictionary *profile;
@property(nonatomic,copy) NSDictionary *world;
@property(nonatomic,strong) UIImage *logo;
@end

@implementation WWInstanceHome
- (instancetype)initWithLaunch:(WWMobileLaunch)launch {
    if ((self = [super initWithNibName:nil bundle:nil])) _launch = [launch copy];
    return self;
}
- (BOOL)prefersStatusBarHidden { return YES; }
- (UIInterfaceOrientationMask)supportedInterfaceOrientations { return UIInterfaceOrientationMaskLandscape; }
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = [UIColor colorWithRed:.045 green:.055 blue:.058 alpha:1];
    // These images also ship with the desktop title. Downsample display copies
    // so the small home overlay doesn't retain a 3024-square decoded logo.
    NSURL *assets = child(NSBundle.mainBundle.resourceURL, @"EngineAssets");
    UIImage *studio = [UIImage imageWithContentsOfFile:child(assets, @"Art/AudioWorkstation/StudioBackdrop/studio.png").path];
    UIImageView *backdrop = [[UIImageView alloc] initWithImage:[studio imageByPreparingThumbnailOfSize:CGSizeMake(1280, 800)]];
    backdrop.contentMode = UIViewContentModeScaleAspectFill; backdrop.frame = self.view.bounds;
    backdrop.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    backdrop.alpha = .36; backdrop.clipsToBounds = YES;
    [self.view addSubview:backdrop];
    self.scroll = [UIScrollView new]; self.scroll.translatesAutoresizingMaskIntoConstraints = NO;
    self.stack = [UIStackView new]; self.stack.axis = UILayoutConstraintAxisVertical;
    self.stack.spacing = 7; self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.scroll]; [self.scroll addSubview:self.stack];
    UILayoutGuide *area = self.view.safeAreaLayoutGuide, *content = self.scroll.contentLayoutGuide;
    NSLayoutConstraint *width = [self.scroll.widthAnchor constraintEqualToAnchor:area.widthAnchor multiplier:.90];
    width.priority = UILayoutPriorityDefaultHigh;
    [NSLayoutConstraint activateConstraints:@[
        width, [self.scroll.widthAnchor constraintLessThanOrEqualToConstant:620],
        [self.scroll.centerXAnchor constraintEqualToAnchor:area.centerXAnchor],
        [self.scroll.topAnchor constraintEqualToAnchor:area.topAnchor],
        [self.scroll.bottomAnchor constraintEqualToAnchor:area.bottomAnchor],
        [self.stack.widthAnchor constraintEqualToAnchor:self.scroll.frameLayoutGuide.widthAnchor],
        [self.stack.leadingAnchor constraintEqualToAnchor:content.leadingAnchor],
        [self.stack.trailingAnchor constraintEqualToAnchor:content.trailingAnchor],
        [self.stack.topAnchor constraintEqualToAnchor:content.topAnchor constant:12],
        [self.stack.bottomAnchor constraintEqualToAnchor:content.bottomAnchor constant:-12]
    ]];
    NSString *asset = [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"EngineAssets/Procedures/Assets/PauseMenu/title_logo.png"];
    self.logo = [[UIImage imageWithContentsOfFile:asset] imageByPreparingThumbnailOfSize:CGSizeMake(200, 200)];
    [self showInstances];
}
- (void)page:(NSString *)title {
    for (UIView *v in self.stack.arrangedSubviews.copy) { [self.stack removeArrangedSubview:v]; [v removeFromSuperview]; }
    [self.scroll setContentOffset:CGPointZero animated:NO];
    if (self.logo) {
        UIImageView *logo = [[UIImageView alloc] initWithImage:self.logo];
        logo.contentMode = UIViewContentModeScaleAspectFit;
        [logo.heightAnchor constraintEqualToConstant:58].active = YES;
        [self.stack addArrangedSubview:logo];
    }
    UILabel *label = [UILabel new]; label.text = title; label.textColor = UIColor.whiteColor;
    label.textAlignment = NSTextAlignmentCenter; label.numberOfLines = 0;
    label.font = [UIFont preferredFontForTextStyle:UIFontTextStyleTitle2]; [self.stack addArrangedSubview:label];
    UIAccessibilityPostNotification(UIAccessibilityScreenChangedNotification, label);
}
- (void)row:(NSString *)title action:(void (^)(void))action {
    UIButton *button = [UIButton buttonWithType:UIButtonTypeCustom];
    [button setTitle:title forState:UIControlStateNormal]; button.titleLabel.numberOfLines = 0;
    button.titleLabel.textAlignment = NSTextAlignmentCenter;
    button.titleLabel.font = [UIFont preferredFontForTextStyle:UIFontTextStyleHeadline];
    button.backgroundColor = [UIColor colorWithRed:.90 green:.88 blue:.83 alpha:1];
    [button setTitleColor:[UIColor colorWithWhite:.14 alpha:1] forState:UIControlStateNormal];
    [button.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
    [button addAction:[UIAction actionWithHandler:^(__unused UIAction *event){ action(); }] forControlEvents:UIControlEventTouchUpInside];
    [self.stack addArrangedSubview:button];
}
- (void)error:(NSString *)message {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"Mirror" message:message preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"Back" style:UIAlertActionStyleCancel handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)askName:(NSString *)title taken:(NSArray *)items completion:(void (^)(NSString *))done {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:title message:nil preferredStyle:UIAlertControllerStyleAlert];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field){ field.placeholder = @"Name"; }];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"Create" style:UIAlertActionStyleDefault handler:^(__unused UIAlertAction *a){
        NSString *name = [alert.textFields.firstObject.text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        if (!validName(name)) { [self error:@"Enter a name between 1 and 64 characters."]; return; }
        for (NSDictionary *item in items) if ([name caseInsensitiveCompare:item[@"name"]] == NSOrderedSame) {
            [self error:@"That name is already in use."]; return;
        }
        done(name);
    }]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (NSArray *)profiles {
    NSMutableArray *items = [NSMutableArray new];
    NSURL *defaultFile = child(child(profilesDirectory(), @"default"), @"instance.json");
    if (![NSFileManager.defaultManager fileExistsAtPath:defaultFile.path])
        [items addObject:@{@"schema_version":@1, @"name":@"Default", @"id":@"default", @"enabled":@[]}];
    for (NSURL *dir in children(profilesDirectory())) {
        NSDictionary *item = readObject(child(dir, @"instance.json"));
        if (validProfile(item, dir.lastPathComponent)) [items addObject:item];
    }
    return byName(items);
}
- (void)showInstances {
    [self page:@"Instances"];
    NSArray *items = [self profiles]; __weak typeof(self) owner = self;
    for (NSDictionary *item in items) [self row:item[@"name"] action:^{
        owner.profile = item; [owner showInstance];
    }];
    [self row:@"Create instance" action:^{
        [owner askName:@"Create instance" taken:items completion:^(NSString *name){
            NSDictionary *item = @{@"schema_version":@1, @"name":name, @"id":newId(), @"enabled":@[]};
            NSError *error = nil;
            if (!saveObject(item, child(child(profilesDirectory(), item[@"id"]), @"instance.json"), &error)) { [owner error:error.localizedDescription]; return; }
            owner.profile = item; [owner showInstance];
        }];
    }];
}
- (NSURL *)worldsDir { return child(child(profilesDirectory(), self.profile[@"id"]), @"Worlds"); }
- (NSURL *)outputFor:(NSString *)identifier {
    return [self.profile[@"id"] isEqual:@"default"] && [identifier isEqual:legacyId] ? ww_ios_default_output() : child([self worldsDir], identifier);
}
- (NSArray *)worlds {
    NSMutableArray *items = [NSMutableArray new];
    if ([self.profile[@"id"] isEqual:@"default"])
        [items addObject:@{@"id":legacyId, @"name":@"Original theatre", @"kind":@"world", @"session":legacyId}];
    for (NSURL *dir in children([self worldsDir])) {
        NSDictionary *world = readObject(child(dir, @"world.json"));
        if (safeId(dir.lastPathComponent) && [world[@"id"] isEqual:dir.lastPathComponent] &&
            [world[@"version"] isEqual:@1] && validName(world[@"name"]) && safeId(world[@"session"]) &&
            ([@[@"world",@"daw"] containsObject:world[@"kind"]]))
            [items addObject:world];
    }
    return byName(items);
}
- (void)showInstance {
    [self page:self.profile[@"name"]]; __weak typeof(self) owner = self;
    [self row:@"Worlds and DAW sessions" action:^{ [owner showWorlds]; }];
    [self row:@"Mods" action:^{ [owner showMods]; }];
    [self row:@"Back to instances" action:^{ [owner showInstances]; }];
}
- (void)showMods {
    [self page:[NSString stringWithFormat:@"%@ · Mods", self.profile[@"name"]]];
    NSURL *assets = child(NSBundle.mainBundle.resourceURL, @"EngineAssets/Mods");
    NSMutableArray *installed = [NSMutableArray new];
    for (NSURL *dir in children(assets)) {
        NSDictionary *item = readObject(child(dir, @"mod.json"));
        if (safeId(item[@"id"]) && validName(item[@"name"])) [installed addObject:item];
    }
    __weak typeof(self) owner = self;
    for (NSDictionary *mod in byName(installed)) {
        NSString *identifier = mod[@"id"];
        BOOL enabled = [self.profile[@"enabled"] containsObject:identifier];
        NSString *name = [identifier isEqual:@"color-distortion"] ? @"Color Distortion" : mod[@"name"];
        [self row:[NSString stringWithFormat:@"%@  ·  %@", name, enabled ? @"On" : @"Off"] action:^{
            NSMutableArray *selection = [owner.profile[@"enabled"] mutableCopy];
            if (enabled) [selection removeObject:identifier]; else [selection addObject:identifier];
            NSMutableDictionary *updated = [owner.profile mutableCopy]; updated[@"enabled"] = selection;
            NSError *error = nil;
            if (!saveObject(updated, child(child(profilesDirectory(), updated[@"id"]), @"instance.json"), &error)) { [owner error:error.localizedDescription]; return; }
            CGPoint offset = owner.scroll.contentOffset;
            owner.profile = updated; [owner showMods];
            [owner.scroll layoutIfNeeded]; [owner.scroll setContentOffset:offset animated:NO];
        }];
    }
    [self row:@"Back" action:^{ [owner showInstance]; }];
}
- (void)showWorlds {
    [self page:@"Worlds and DAW sessions"];
    __weak typeof(self) owner = self; NSArray *worlds = [self worlds];
    for (NSDictionary *world in worlds) {
        NSString *title = [NSString stringWithFormat:@"%@  ·  %@", world[@"name"], [world[@"kind"] isEqual:@"daw"] ? @"DAW session" : @"World"];
        [self row:title action:^{ owner.world = world; [owner showWorld]; }];
    }
    [self row:@"Create new world" action:^{ [owner createWorld:NO]; }];
    [self row:@"Create DAW session" action:^{ [owner createWorld:YES]; }];
    [self row:@"Back" action:^{ [owner showInstance]; }];
}
- (void)createWorld:(BOOL)daw {
    __weak typeof(self) owner = self;
    [self askName:daw ? @"Create DAW session" : @"Create world" taken:[self worlds] completion:^(NSString *name){
        NSURL *worlds = [owner worldsDir]; NSString *identifier = newId();
        NSDictionary *world = @{@"version":@1, @"name":name, @"id":identifier, @"session":identifier, @"kind":daw ? @"daw" : @"world"};
        [owner page:@"Creating session…"];
        NSThread *worker = [[NSThread alloc] initWithBlock:^{ @autoreleasepool {
            NSFileManager *files = NSFileManager.defaultManager;
            NSURL *staging = child(worlds, [@".creating-" stringByAppendingString:identifier]);
            NSURL *ws = child(staging, @"USER/Workstation"); NSError *error = nil;
            BOOL ok = [files createDirectoryAtURL:ws withIntermediateDirectories:YES attributes:nil error:&error] &&
                ww_ios_create_world_session(child(ws, @"Current.wormwood").fileSystemRepresentation) &&
                saveObject(world, child(staging, @"world.json"), &error) &&
                [files moveItemAtURL:staging toURL:child(worlds, identifier) error:&error];
            if (!ok) [files removeItemAtURL:staging error:nil];
            dispatch_async(dispatch_get_main_queue(), ^{
                if (ok) { owner.world = world; [owner showWorld]; }
                else { [owner showWorlds]; [owner error:error.localizedDescription ?: @"Could not create the DAW session."]; }
            });
        }}];
        worker.stackSize = WW_IOS_SESSION_STACK_MIB * 1024u * 1024u; [worker start];
    }];
}
- (NSString *)sessionId {
    if ([self.world[@"id"] isEqual:legacyId]) {
        NSDictionary *saved = readObject(child(child(profilesDirectory(), @"default"), @"original-world.json"));
        if (safeId(saved[@"session"])) return saved[@"session"];
    }
    return self.world[@"session"];
}
- (void)launchDaw:(BOOL)daw {
    NSString *session = [self sessionId]; NSURL *sessionOutput = [self outputFor:session];
    BOOL original = [self.profile[@"id"] isEqual:@"default"] && [session isEqual:legacyId];
    if (!original && ![NSFileManager.defaultManager fileExistsAtPath:child(sessionOutput, @"USER/Workstation/Current.wormwood").path]) {
        [self error:@"Session file unavailable. Choose another session for this world."]; return;
    }
    NSURL *output = [self outputFor:self.world[@"id"]];
    WWMobileLaunch launch = self.launch;
    NSString *instance = self.profile[@"id"]; NSURL *sessionUser = child(sessionOutput, @"USER");
    [self dismissViewControllerAnimated:NO completion:^{ launch(instance, output, sessionUser, daw); }];
}
- (void)showWorld {
    [self page:self.world[@"name"]]; __weak typeof(self) owner = self;
    BOOL daw = [self.world[@"kind"] isEqual:@"daw"];
    if (!daw) [self row:@"Enter world" action:^{ [owner launchDaw:NO]; }];
    [self row:@"Open DAW session" action:^{ [owner launchDaw:YES]; }];
    if (!daw) {
        NSString *current = [self sessionId], *name = @"Unavailable";
        for (NSDictionary *w in [self worlds]) if ([w[@"id"] isEqual:current]) name = w[@"name"];
        [self row:[NSString stringWithFormat:@"Choose session  ·  %@", name] action:^{ [owner showSessions]; }];
    }
    [self row:@"Back" action:^{ [owner showWorlds]; }];
}
- (void)showSessions {
    [self page:@"Choose DAW session"]; __weak typeof(self) owner = self;
    for (NSDictionary *entry in [self worlds]) [self row:entry[@"name"] action:^{
        if (![entry[@"id"] isEqual:legacyId] && ![NSFileManager.defaultManager fileExistsAtPath:child([owner outputFor:entry[@"id"]], @"USER/Workstation/Current.wormwood").path]) {
            [owner error:@"That session file is unavailable."]; return;
        }
        NSMutableDictionary *updated = [owner.world mutableCopy]; updated[@"session"] = entry[@"id"];
        NSURL *file = [updated[@"id"] isEqual:legacyId] ? child(child(profilesDirectory(), @"default"), @"original-world.json") :
            child([owner outputFor:updated[@"id"]], @"world.json");
        NSError *error = nil;
        if (!saveObject(updated, file, &error)) { [owner error:error.localizedDescription]; return; }
        owner.world = updated; [owner showWorld];
    }];
    [self row:@"Back" action:^{ [owner showWorld]; }];
}
@end
