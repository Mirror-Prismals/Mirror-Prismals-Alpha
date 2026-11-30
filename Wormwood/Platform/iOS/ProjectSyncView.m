#import "ProjectSyncView.h"
#import "../LocalProjectSync.h"
#import <AVFoundation/AVFoundation.h>

extern bool ww_ios_sync_project(const void *envelope, size_t len, const void *project, size_t projectLen, const char *destination);
extern bool ww_ios_plan_sync_review(const char *ancestor, const char *phone, const char *desktop,
                                    const void *request, size_t len, const char *directory);

static NSURL *currentProject(NSURL *directory) {
    return [directory URLByAppendingPathComponent:@"Current.wormwood"];
}
static NSURL *baseManifest(NSURL *directory) {
    return [directory URLByAppendingPathComponent:@".mirror-phone-base.json"];
}
static NSURL *ancestorProject(NSURL *directory) {
    return [directory URLByAppendingPathComponent:@".mirror-phone-ancestor.wormwood"];
}
static NSData *readProject(NSURL *url) {
    return [NSData dataWithContentsOfURL:url options:NSDataReadingMappedIfSafe error:nil];
}
static NSDictionary *dictionary(NSData *data) {
    if (!data.length) return nil;
    id object = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    return [object isKindOfClass:NSDictionary.class] ? object : nil;
}
static NSData *jsonData(NSDictionary *object) {
    return [NSJSONSerialization dataWithJSONObject:object options:0 error:nil];
}
static NSDictionary *sessionBase(NSDictionary *object) {
    NSString *identity = object[@"session_id"];
    NSNumber *revision = object[@"revision"];
    if (![identity isKindOfClass:NSString.class] || identity.length == 0 || identity.length > 128 ||
        ![revision isKindOfClass:NSNumber.class] || CFGetTypeID((__bridge CFTypeRef)revision) == CFBooleanGetTypeID()) return nil;
    double number = revision.doubleValue;
    if (number < 0 || number > 9007199254740991. || floor(number) != number) return nil;
    return @{@"session_id":identity, @"revision":revision};
}
static NSData *prepareProject(NSData *envelope, NSData *project) {
    NSString *filename = [@"mirror-project-" stringByAppendingString:NSUUID.UUID.UUIDString];
    NSURL *temp = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:filename]];
    BOOL prepared = ww_ios_sync_project(envelope.bytes, envelope.length, project.bytes, project.length, temp.fileSystemRepresentation);
    NSData *contents = prepared ? [NSData dataWithContentsOfURL:temp options:NSDataReadingMappedIfSafe error:nil] : nil;
    [NSFileManager.defaultManager removeItemAtURL:temp error:nil];
    return contents;
}
static NSString *activateProject(NSURL *directory, NSData *bytes, NSDictionary *base, BOOL *backup) {
    if (!bytes.length) return @"This project could not be opened on the phone.";
    NSFileManager *files = NSFileManager.defaultManager;
    NSError *error = nil;
    if (![files createDirectoryAtURL:directory withIntermediateDirectories:YES attributes:nil error:&error])
        return error.localizedDescription;
    NSURL *current = currentProject(directory);
    BOOL changesCurrent = ![readProject(current) isEqualToData:bytes];
    if (changesCurrent && [files fileExistsAtPath:current.path]) {
        NSURL *backups = [directory URLByAppendingPathComponent:@"Sync Backups" isDirectory:YES];
        if (![files createDirectoryAtURL:backups withIntermediateDirectories:YES attributes:nil error:&error])
            return error.localizedDescription;
        NSString *name = [NSUUID.UUID.UUIDString stringByAppendingPathExtension:@"wormwood"];
        if (![files copyItemAtURL:current toURL:[backups URLByAppendingPathComponent:name] error:&error])
            return error.localizedDescription;
        *backup = YES;
    }
    // Publish the revision last. A terminated write can leave an unlinked
    // project, but cannot associate a new copy with the earlier revision.
    NSURL *manifest = baseManifest(directory);
    if ([files fileExistsAtPath:manifest.path] && ![files removeItemAtURL:manifest error:&error])
        return error.localizedDescription;
    if (changesCurrent && ![bytes writeToURL:current options:NSDataWritingAtomic error:&error])
        return error.localizedDescription;
    NSMutableDictionary *snapshot = [base mutableCopy];
    snapshot[@"has_ancestor"] = @YES;
    if (![bytes writeToURL:ancestorProject(directory) options:NSDataWritingAtomic error:&error] ||
        ![jsonData(snapshot) writeToURL:manifest options:NSDataWritingAtomic error:&error])
        return @"Project saved on this phone. Pull again before sending so Mirror can record its desktop revision.";
    return nil;
}

@interface WWProjectSyncViewController () <AVCaptureMetadataOutputObjectsDelegate>
@property(nonatomic,copy) NSString *pairingLink;
@property(nonatomic,strong) NSURL *directory;
@property(nonatomic,copy) void (^onClose)(NSString *);
@property(nonatomic,copy) NSDictionary *desktop;
@property(nonatomic,strong) UILabel *status;
@property(nonatomic,strong) UIButton *pull,*send,*back,*connect,*scan;
@property(nonatomic) BOOL busy;
@property(nonatomic,strong) UIScrollView *scroll;
@property(nonatomic,strong) UIStackView *stack,*reviewPanel;
@property(nonatomic,strong) NSURL *reviewDirectory;
@property(nonatomic,copy) NSDictionary *reviewDesktop;
@property(nonatomic,strong) NSMutableDictionary<NSString *,NSString *> *reviewChoices;
@property(nonatomic,strong) AVCaptureSession *camera;
@property(nonatomic,strong) AVCaptureVideoPreviewLayer *preview;
@property(nonatomic,strong) UIView *scanner;
@property(nonatomic,strong) dispatch_queue_t cameraQueue;
@end

@implementation WWProjectSyncViewController
- (instancetype)initWithDirectory:(NSURL *)directory pairingLink:(NSString *)link onClose:(void (^)(NSString *))onClose {
    self = [super initWithNibName:nil bundle:nil];
    if (self) {
        _directory = [directory copy];
        _pairingLink = [link copy];
        _onClose = [onClose copy];
        _cameraQueue = dispatch_queue_create("net.prismals.project-sync.camera", DISPATCH_QUEUE_SERIAL);
    }
    return self;
}
- (UIButton *)control:(NSString *)title action:(SEL)selector {
    UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
    [button setTitle:title forState:UIControlStateNormal];
    if (selector) [button addTarget:self action:selector forControlEvents:UIControlEventTouchUpInside];
    [button.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
    return button;
}
- (UILabel *)label:(NSString *)text style:(UIFontTextStyle)style {
    UILabel *label = [UILabel new];
    label.numberOfLines = 0;
    label.text = text;
    label.textColor = UIColor.whiteColor;
    label.font = [UIFont preferredFontForTextStyle:style];
    label.adjustsFontForContentSizeCategory = YES;
    return label;
}
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;
    UIScrollView *scroll = [UIScrollView new];
    self.scroll = scroll;
    scroll.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:scroll];
    UIStackView *stack = [UIStackView new];
    self.stack = stack;
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    stack.axis = UILayoutConstraintAxisVertical;
    stack.spacing = 8;
    [scroll addSubview:stack];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [scroll.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor],
        [scroll.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor],
        [scroll.topAnchor constraintEqualToAnchor:safe.topAnchor],
        [scroll.bottomAnchor constraintEqualToAnchor:safe.bottomAnchor],
        [stack.leadingAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.leadingAnchor constant:24],
        [stack.trailingAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.trailingAnchor constant:-24],
        [stack.widthAnchor constraintEqualToAnchor:scroll.frameLayoutGuide.widthAnchor constant:-48],
        [stack.topAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.topAnchor constant:12],
        [stack.bottomAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.bottomAnchor constant:-12]
    ]];
    [stack addArrangedSubview:[self label:@"Project sync" style:UIFontTextStyleTitle2]];
    [stack addArrangedSubview:[self label:@"On the Mac, open Sleep (Host) and choose Pair iPhone. Connect both devices to the same network." style:UIFontTextStyleBody]];
    self.status = [self label:@"Ready to pair." style:UIFontTextStyleBody];
    [stack addArrangedSubview:self.status];
    self.scan = [self control:@"Scan pairing code" action:@selector(scanCode)];
    self.connect = [self control:@"Enter pairing link" action:@selector(enterLink)];
    self.pull = [self control:@"Pull project from desktop" action:@selector(confirmPull)];
    self.send = [self control:@"Send edits to desktop" action:@selector(sendProject)];
    self.back = [self control:@"Return to DAW" action:@selector(closeSync)];
    for (UIButton *button in @[self.scan,self.connect,self.pull,self.send,self.back]) [stack addArrangedSubview:button];
    [self updateButtons];
    if (self.pairingLink) [self connectWithLink:self.pairingLink];
}
- (void)updateButtons {
    BOOL idle = !self.busy && !self.reviewDirectory;
    self.connect.enabled = self.scan.enabled = self.back.enabled = idle;
    self.pull.enabled = self.send.enabled = idle && self.desktop != nil;
}
- (void)showStatus:(NSString *)text success:(BOOL)success {
    self.busy = NO;
    self.status.text = text;
    self.status.textColor = success ? UIColor.systemGreenColor : UIColor.systemRedColor;
    [self updateButtons];
    UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification,text);
}
- (void)pending:(NSString *)message {
    self.busy = YES;
    self.reviewPanel.userInteractionEnabled = NO;
    self.status.text = message;
    self.status.textColor = UIColor.whiteColor;
    [self updateButtons];
}
- (void)closeSync {
    [self dismissViewControllerAnimated:YES completion:^{ self.onClose(self.pairingLink); }];
}
- (void)enterLink {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"Pairing link" message:nil preferredStyle:UIAlertControllerStyleAlert];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field) {
        field.placeholder = @"Paste the link from the Mac";
        field.autocorrectionType = UITextAutocorrectionTypeNo;
        field.autocapitalizationType = UITextAutocapitalizationTypeNone;
        field.keyboardType = UIKeyboardTypeURL;
        field.secureTextEntry = YES;
    }];
    __weak UIAlertController *prompt = alert;
    [alert addAction:[UIAlertAction actionWithTitle:@"Connect" style:UIAlertActionStyleDefault handler:^(__unused UIAlertAction *action) {
        [self connectWithLink:prompt.textFields.firstObject.text];
    }]];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)connectWithLink:(NSString *)link {
    if (!WWIsProjectSyncLink(link)) { [self showStatus:@"Connection failed. Use the link from Pair iPhone." success:NO]; return; }
    self.desktop = nil;
    [self pending:@"Connecting to desktop…"];
    WWRequestProjectSync(link, WWProjectSyncHistory, nil, ^(NSData *data, NSString *error) {
        NSDictionary *base = sessionBase(dictionary(data));
        if (!base) { [self showStatus:error ?: @"The desktop returned invalid session information." success:NO]; return; }
        self.desktop = base;
        self.pairingLink = link;
        [self showStatus:@"Connected to desktop." success:YES];
    });
}
- (void)confirmPull {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"Open desktop project?"
        message:@"Mirror saves a backup of your current phone project before opening the desktop copy."
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"Pull project" style:UIAlertActionStyleDefault handler:^(__unused UIAlertAction *action) {
        [self pullProject];
    }]];
    [self presentViewController:alert animated:YES completion:nil];
}
- (void)pullProject {
    [self pending:@"Receiving project…"];
    WWRequestProjectSync(self.pairingLink, WWProjectSyncPull, nil, ^(NSData *data, NSString *error) {
        if (error) { [self showStatus:error success:NO]; return; }
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            NSDictionary *base;
            @autoreleasepool { base = sessionBase(dictionary(data)); }
            BOOL backup = NO;
            NSString *failure = [base[@"session_id"] isEqual:self.desktop[@"session_id"]]
                ? activateProject(self.directory, prepareProject(data, nil), base, &backup) : @"The desktop session changed. Reconnect before pulling.";
            dispatch_async(dispatch_get_main_queue(), ^{
                if (failure) { [self showStatus:failure success:NO]; return; }
                self.desktop = base;
                [self showStatus:backup ? @"Project ready. Previous phone copy saved in Sync Backups." : @"Project ready. Return to DAW to edit it." success:YES];
            });
        });
    });
}
- (void)sendProject {
    NSDictionary *manifest = dictionary([NSData dataWithContentsOfURL:baseManifest(self.directory)]);
    NSDictionary *base = sessionBase(manifest);
    if (![base[@"session_id"] isEqual:self.desktop[@"session_id"]]) {
        [self showStatus:@"Pull a project from this desktop before sending edits." success:NO]; return;
    }
    [self pending:@"Checking the Mac revision…"];
    WWRequestProjectSync(self.pairingLink, WWProjectSyncHistory, nil, ^(NSData *data, NSString *error) {
        NSDictionary *latest = sessionBase(dictionary(data));
        if (error || ![latest[@"session_id"] isEqual:base[@"session_id"]]) {
            [self showStatus:error ?: @"The desktop session changed. Reconnect before sending." success:NO]; return;
        }
        self.desktop = latest;
        if ([latest[@"revision"] isEqual:base[@"revision"]]) {
            [self sendSavedProject:currentProject(self.directory) to:latest];
        } else {
            [self openReviewFor:base hasAncestor:[manifest[@"has_ancestor"] isEqual:@YES]];
        }
    });
}

- (void)sendSavedProject:(NSURL *)projectURL to:(NSDictionary *)base {
    [self pending:@"Preparing saved edits…"];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSData *project = readProject(projectURL);
        NSData *payload = project.length ? prepareProject(jsonData(base), project) : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!payload) { [self endReview]; [self showStatus:@"Could not prepare this project. Your phone copy is preserved." success:NO]; return; }
            [self pending:@"Sending saved edits…"];
            WWRequestProjectSync(self.pairingLink, WWProjectSyncSend, payload, ^(NSData *data, NSString *error) {
                NSDictionary *response = dictionary(data);
                NSDictionary *receipt = sessionBase(response);
                NSNumber *current = base[@"revision"];
                NSNumber *accepted = receipt[@"revision"];
                BOOL revisionMatches = [accepted isEqual:current] || [accepted isEqual:@(current.unsignedLongLongValue + 1)];
                if (![response[@"ok"] isEqual:@YES] || ![receipt[@"session_id"] isEqual:base[@"session_id"]] || !revisionMatches) {
                    NSString *detail = [response[@"error"] isKindOfClass:NSString.class] ? response[@"error"] : nil;
                    [self endReview];
                    [self showStatus:error ?: detail ?: @"Edits were not confirmed. Your phone copy is preserved." success:NO]; return;
                }
                self.desktop = receipt;
                dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
                    BOOL backup = NO;
                    NSString *failure = activateProject(self.directory, project, receipt, &backup);
                    dispatch_async(dispatch_get_main_queue(), ^{
                        [self endReview];
                        if (failure) [self showStatus:[@"Desktop accepted the edits. " stringByAppendingString:failure] success:NO];
                        else [self showStatus:backup ? @"Edits synced. Previous phone copy saved in Sync Backups." : @"Edits sent to desktop." success:YES];
                    });
                });
            });
        });
    });
}

- (void)openReviewFor:(NSDictionary *)base hasAncestor:(BOOL)hasAncestor {
    [self pending:@"Downloading the Mac version…"];
    NSString *session = base[@"session_id"];
    WWRequestProjectSync(self.pairingLink, WWProjectSyncPull, nil, ^(NSData *data, NSString *error) {
        if (error) { [self showStatus:error success:NO]; return; }
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            NSDictionary *latest;
            @autoreleasepool { latest = sessionBase(dictionary(data)); }
            NSURL *work = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:
                [@"mirror-project-review-" stringByAppendingString:NSUUID.UUID.UUIDString]] isDirectory:YES];
            NSFileManager *files = NSFileManager.defaultManager;
            NSData *desktopProject = [latest[@"session_id"] isEqual:session] ? prepareProject(data, nil) : nil;
            BOOL saved = desktopProject.length && [files createDirectoryAtURL:work withIntermediateDirectories:NO attributes:nil error:nil]
                && [desktopProject writeToURL:[work URLByAppendingPathComponent:@"desktop.wormwood"] options:0 error:nil]
                && [files copyItemAtURL:currentProject(self.directory) toURL:[work URLByAppendingPathComponent:@"phone.wormwood"] error:nil];
            if (saved && hasAncestor && [files fileExistsAtPath:ancestorProject(self.directory).path])
                [files copyItemAtURL:ancestorProject(self.directory) toURL:[work URLByAppendingPathComponent:@"ancestor.wormwood"] error:nil];
            if (!saved) [files removeItemAtURL:work error:nil];
            dispatch_async(dispatch_get_main_queue(), ^{
                if (!saved) { [self showStatus:@"Couldn't prepare both project versions. Your phone copy is preserved." success:NO]; return; }
                self.desktop = latest;
                self.reviewDesktop = latest;
                self.reviewDirectory = work;
                self.reviewChoices = [NSMutableDictionary new];
                [self planReviewKeepingPhone:NO];
            });
        });
    });
}

- (NSURL *)reviewFile:(NSString *)name {
    return [self.reviewDirectory URLByAppendingPathComponent:name];
}
- (void)endReview {
    if (self.reviewDirectory) [NSFileManager.defaultManager removeItemAtURL:self.reviewDirectory error:nil];
    self.reviewDirectory = nil;
    self.reviewDesktop = nil;
    self.reviewChoices = nil;
    [self.reviewPanel removeFromSuperview];
    self.reviewPanel = nil;
}
- (void)cancelReview {
    [self endReview];
    [self showStatus:@"Review closed. Both versions are kept." success:YES];
}
- (void)planReviewKeepingPhone:(BOOL)keepPhone {
    [self pending:@"Comparing the projects…"];
    NSURL *directory = self.reviewDirectory;
    NSURL *phone = [self reviewFile:@"phone.wormwood"], *mac = [self reviewFile:@"desktop.wormwood"];
    NSURL *ancestor = [self reviewFile:@"ancestor.wormwood"];
    NSData *request = jsonData(@{@"choices":self.reviewChoices, @"keep_phone":@(keepPhone)});
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        BOOL prepared = ww_ios_plan_sync_review(ancestor.fileSystemRepresentation, phone.fileSystemRepresentation, mac.fileSystemRepresentation,
                                               request.bytes, request.length, directory.fileSystemRepresentation);
        NSDictionary *plan = prepared ? dictionary([NSData dataWithContentsOfURL:
            [directory URLByAppendingPathComponent:@"plan.json"]]) : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!plan) {
                [self endReview];
                [self showStatus:@"Could not review these changes. Both versions are kept." success:NO];
            } else if (keepPhone && [plan[@"ready"] isEqual:@YES]) {
                [self sendReviewCandidate];
            } else {
                [self renderReview:plan];
            }
        });
    });
}

- (void)renderReview:(NSDictionary *)plan {
    BOOL first = self.reviewPanel == nil;
    [self.reviewPanel removeFromSuperview];
    self.reviewPanel = [UIStackView new];
    self.reviewPanel.axis = UILayoutConstraintAxisVertical;
    self.reviewPanel.spacing = 8;
    self.reviewPanel.layoutMargins = UIEdgeInsetsMake(12, 0, 12, 0);
    self.reviewPanel.layoutMarginsRelativeArrangement = YES;
    [self.stack addArrangedSubview:self.reviewPanel];
    [self.reviewPanel addArrangedSubview:[self label:@"Review sync changes" style:UIFontTextStyleTitle2]];
    NSArray *conflicts = plan[@"conflicts"];
    BOOL ready = [plan[@"ready"] isEqual:@YES];
    NSString *notice = [plan[@"notice"] isKindOfClass:NSString.class] ? plan[@"notice"] : nil;
    NSString *message = notice ?: (conflicts.count ?
        @"Choose a version for each conflict. Other changes are combined." : @"The edits can be combined.");
    [self.reviewPanel addArrangedSubview:[self label:message style:UIFontTextStyleBody]];
    __weak WWProjectSyncViewController *owner = self;
    for (NSDictionary *item in conflicts) {
        UILabel *label = [self label:item[@"label"] style:UIFontTextStyleHeadline];
        [self.reviewPanel addArrangedSubview:label];
        for (NSString *side in @[@"phone", @"desktop"]) {
            BOOL chosen = [item[@"chosen"] isEqual:side];
            NSString *title = [NSString stringWithFormat:@"%@%@ · %@",chosen ? @"✓ " : @"",
                [side isEqual:@"phone"] ? @"iPhone" : @"Mac", item[side]];
            UIButton *choice = [self control:title action:NULL];
            choice.titleLabel.lineBreakMode = NSLineBreakByTruncatingTail;
            if (chosen) choice.accessibilityTraits |= UIAccessibilityTraitSelected;
            [choice addAction:[UIAction actionWithHandler:^(__unused UIAction *action) {
                WWProjectSyncViewController *view = owner;
                if (!view || view.busy) return;
                view.reviewChoices[item[@"path"]] = side;
                [view planReviewKeepingPhone:NO];
            }] forControlEvents:UIControlEventTouchUpInside];
            [self.reviewPanel addArrangedSubview:choice];
        }
    }
    UIButton *merge = [self control:@"Send merged version" action:@selector(sendReviewCandidate)];
    merge.enabled = ready;
    [self.reviewPanel addArrangedSubview:merge];
    [self.reviewPanel addArrangedSubview:[self control:@"Use Mac version on phone" action:@selector(useDesktopVersion)]];
    UIButton *phone = [self control:@"Keep phone version" action:@selector(confirmPhoneVersion)];
    phone.enabled = [plan[@"phone_allowed"] isEqual:@YES];
    [self.reviewPanel addArrangedSubview:phone];
    [self.reviewPanel addArrangedSubview:[self control:@"Cancel review" action:@selector(cancelReview)]];
    [self showStatus:@"Review the two versions before syncing." success:YES];
    if (first) {
        [self.view layoutIfNeeded];
        CGRect region = [self.reviewPanel convertRect:self.reviewPanel.bounds toView:self.scroll];
        region.size.height = MIN(region.size.height, self.scroll.bounds.size.height);
        [self.scroll scrollRectToVisible:region animated:YES];
    }
}
- (void)confirmPhoneVersion {
    if (self.busy) return;
    UIAlertController *prompt = [UIAlertController alertControllerWithTitle:@"Send the phone version?"
        message:@"The Mac keeps its previous revision in history and retains its current desktop plug-in settings."
        preferredStyle:UIAlertControllerStyleAlert];
    [prompt addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:nil]];
    [prompt addAction:[UIAlertAction actionWithTitle:@"Keep phone version" style:UIAlertActionStyleDefault handler:^(__unused UIAlertAction *action) {
        [self planReviewKeepingPhone:YES];
    }]];
    [self presentViewController:prompt animated:YES completion:nil];
}
- (void)sendReviewCandidate {
    // Called after the final choice is rendered, or after the explicit
    // keep-phone confirmation. Another tap cannot send while one is in flight.
    if (!self.reviewDirectory) return;
    self.reviewPanel.userInteractionEnabled = NO;
    [self sendSavedProject:[self reviewFile:@"candidate.wormwood"] to:self.reviewDesktop];
}
- (void)useDesktopVersion {
    if (self.busy) return;
    [self pending:@"Opening the Mac version…"];
    NSURL *file = [self reviewFile:@"desktop.wormwood"];
    NSDictionary *base = self.reviewDesktop;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        BOOL backup = NO;
        NSString *failure = activateProject(self.directory, readProject(file), base, &backup);
        dispatch_async(dispatch_get_main_queue(), ^{
            [self endReview];
            [self showStatus:failure ?: (backup ? @"Mac version ready. Previous phone copy saved in Sync Backups." : @"Mac version ready.") success:!failure];
        });
    });
}
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    self.preview.frame = self.view.bounds;
    AVCaptureConnection *connection = self.preview.connection;
    if (connection.isVideoOrientationSupported) {
        UIInterfaceOrientation orientation = self.view.window.windowScene.interfaceOrientation;
        connection.videoOrientation = orientation == UIInterfaceOrientationLandscapeLeft ?
            AVCaptureVideoOrientationLandscapeLeft : AVCaptureVideoOrientationLandscapeRight;
    }
}
- (void)scanCode {
    if (self.camera || self.busy) return;
    [self pending:@"Opening camera…"];
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL authorized) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (authorized) [self openScanner];
            else [self showStatus:@"Camera unavailable. You can enter the pairing link." success:NO];
        });
    }];
}
- (void)openScanner {
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    AVCaptureDeviceInput *input = device ? [AVCaptureDeviceInput deviceInputWithDevice:device error:nil] : nil;
    AVCaptureSession *camera = [AVCaptureSession new];
    AVCaptureMetadataOutput *output = [AVCaptureMetadataOutput new];
    if (!input || ![camera canAddInput:input]) { [self showStatus:@"Camera unavailable." success:NO]; return; }
    [camera addInput:input];
    if (![camera canAddOutput:output]) { [self showStatus:@"QR scanning unavailable." success:NO]; return; }
    [camera addOutput:output];
    if (![output.availableMetadataObjectTypes containsObject:AVMetadataObjectTypeQRCode]) {
        [self showStatus:@"QR scanning unavailable." success:NO]; return;
    }
    self.camera = camera;
    [output setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];
    output.metadataObjectTypes = @[AVMetadataObjectTypeQRCode];
    self.scanner = [[UIView alloc] initWithFrame:self.view.bounds];
    self.scanner.autoresizingMask = UIViewAutoresizingFlexibleHeight | UIViewAutoresizingFlexibleWidth;
    self.scanner.backgroundColor = UIColor.blackColor;
    [self.view addSubview:self.scanner];
    self.preview = [AVCaptureVideoPreviewLayer layerWithSession:camera];
    self.preview.videoGravity = AVLayerVideoGravityResizeAspectFill;
    [self.scanner.layer addSublayer:self.preview];
    UIButton *cancel = [self control:@"Cancel scan" action:@selector(cancelScan)];
    cancel.backgroundColor = UIColor.blackColor;
    cancel.translatesAutoresizingMaskIntoConstraints = NO;
    [self.scanner addSubview:cancel];
    [NSLayoutConstraint activateConstraints:@[
        [cancel.topAnchor constraintEqualToAnchor:self.scanner.safeAreaLayoutGuide.topAnchor constant:8],
        [cancel.leadingAnchor constraintEqualToAnchor:self.scanner.safeAreaLayoutGuide.leadingAnchor constant:12],
        [cancel.widthAnchor constraintEqualToConstant:124]
    ]];
    [self.view setNeedsLayout];
    dispatch_async(self.cameraQueue, ^{ [camera startRunning]; });
}
- (void)stopScan {
    AVCaptureSession *camera = self.camera;
    self.camera = nil;
    [self.scanner removeFromSuperview];
    self.scanner = nil;
    self.preview = nil;
    if (camera) dispatch_async(self.cameraQueue, ^{ [camera stopRunning]; });
}
- (void)cancelScan {
    [self stopScan];
    self.busy = NO;
    self.status.text = self.desktop ? @"Connected to desktop." : @"Ready to pair.";
    [self updateButtons];
}
- (void)captureOutput:(AVCaptureOutput *)output didOutputMetadataObjects:(NSArray<__kindof AVMetadataObject *> *)objects fromConnection:(AVCaptureConnection *)connection {
    if (!self.camera) return;
    for (AVMetadataMachineReadableCodeObject *code in objects) {
        if (!WWIsProjectSyncLink(code.stringValue)) continue;
        [self stopScan];
        [self connectWithLink:code.stringValue];
        return;
    }
}
@end
