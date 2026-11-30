#import "RemoteView.h"
#import "../LocalProjectSync.h"
#import <AVFoundation/AVFoundation.h>
#import <CoreImage/CoreImage.h>

@interface WWRemoteView()<AVCaptureMetadataOutputObjectsDelegate,NSURLSessionTaskDelegate>
@property UIImage *ruby;
@property NSMutableArray<UIButton*> *buttons;
@property NSMutableSet<NSNumber*> *held;
@property UILabel *status,*clock;
@property NSURLSession *session;
@property NSURL *endpoint;
@property NSString *secret;
@property NSTimer *timer;
@property BOOL polling,sending,connected,landscape;
@property NSUInteger generation,selection;
@property CGPoint left,right;
@property AVCaptureSession *camera;
@property UIView *scanner;
@property AVCaptureVideoPreviewLayer *preview;
@property UIButton *closeButton,*pairButton;
@end
@implementation WWRemoteView
-(instancetype)initWithFrame:(CGRect)frame {
 if((self=[super initWithFrame:frame])){
  self.backgroundColor=UIColor.blackColor;self.multipleTouchEnabled=YES;self.autoresizingMask=UIViewAutoresizingFlexibleWidth|UIViewAutoresizingFlexibleHeight;
  self.buttons=[NSMutableArray new];self.held=[NSMutableSet new];
  self.ruby=[UIImage imageWithContentsOfFile:[NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"EngineAssets/Art/AudioWorkstation/Remote/ruby.png"]];
  self.status=[UILabel new];self.status.text=@"PAIR WITH DESKTOP";self.status.textColor=UIColor.whiteColor;self.status.textAlignment=NSTextAlignmentCenter;self.status.font=[UIFont systemFontOfSize:15 weight:UIFontWeightSemibold];[self addSubview:self.status];
  self.clock=[UILabel new];self.clock.text=@"00:00.0";self.clock.textColor=UIColor.whiteColor;self.clock.textAlignment=NSTextAlignmentCenter;self.clock.font=[UIFont monospacedDigitSystemFontOfSize:32 weight:UIFontWeightRegular];[self addSubview:self.clock];
  self.closeButton=[self button:@"Exit" tag:100];self.pairButton=[self button:@"Pair" tag:101];
  NSArray *labels=@[@"A",@"B",@"X",@"Y",@"L1",@"R1",@"L2",@"R2",@"Select",@"Start",@"L3",@"R3",@"▲",@"▼",@"◀",@"▶",@"↤ Return",@"■ Stop",@"▶ Play",@"● Record",@"L",@"R",@"OK"];
  for(NSUInteger i=0;i<labels.count;i++)[self.buttons addObject:[self button:labels[i] tag:i]];
  for(NSUInteger i=20;i<=21;i++){UIButton*stick=self.buttons[i];[stick removeTarget:nil action:NULL forControlEvents:UIControlEventAllEvents];UIPanGestureRecognizer*pan=[[UIPanGestureRecognizer alloc]initWithTarget:self action:@selector(stickPan:)];pan.maximumNumberOfTouches=1;[stick addGestureRecognizer:pan];}
  NSURLSessionConfiguration *config=[NSURLSessionConfiguration ephemeralSessionConfiguration];config.timeoutIntervalForRequest=2;config.timeoutIntervalForResource=3;self.session=[NSURLSession sessionWithConfiguration:config delegate:self delegateQueue:NSOperationQueue.mainQueue];
  self.timer=[NSTimer scheduledTimerWithTimeInterval:.1 target:self selector:@selector(tick) userInfo:nil repeats:YES];
  [[NSNotificationCenter defaultCenter]addObserver:self selector:@selector(background) name:UIApplicationWillResignActiveNotification object:nil];
 }return self;
}
-(UIButton*)button:(NSString*)title tag:(NSInteger)tag{
 UIButton*b=[UIButton buttonWithType:UIButtonTypeCustom];b.tag=tag;[b setTitle:title forState:UIControlStateNormal];b.titleLabel.font=[UIFont systemFontOfSize:16 weight:UIFontWeightSemibold];b.titleLabel.adjustsFontSizeToFitWidth=YES;b.layer.cornerRadius=14;b.layer.borderWidth=1;b.layer.borderColor=[UIColor colorWithWhite:1 alpha:.35].CGColor;b.backgroundColor=[UIColor colorWithWhite:.08 alpha:.65];b.multipleTouchEnabled=NO;
 [b addTarget:self action:@selector(down:) forControlEvents:UIControlEventTouchDown];[b addTarget:self action:@selector(up:) forControlEvents:UIControlEventTouchUpInside];[b addTarget:self action:@selector(cancel:) forControlEvents:UIControlEventTouchUpOutside|UIControlEventTouchCancel];[self addSubview:b];return b;
}
-(void)drawRect:(CGRect)rect{[self.ruby drawInRect:self.bounds];}
-(void)layoutSubviews{
 [super layoutSubviews];BOOL landscape=self.bounds.size.width>self.bounds.size.height;if(landscape!=self.landscape){self.left=self.right=CGPointZero;[self.held removeAllObjects];self.landscape=landscape;}
 CGRect r=UIEdgeInsetsInsetRect(self.bounds,self.safeAreaInsets);CGFloat w=r.size.width,h=r.size.height,x=r.origin.x,y=r.origin.y;
 self.closeButton.frame=CGRectMake(x+12,y+8,58,38);self.pairButton.frame=CGRectMake(x+w-70,y+8,58,38);self.status.frame=CGRectMake(x+74,y+8,w-148,34);self.clock.frame=CGRectMake(x+w*.25,y+48,w*.5,44);self.clock.hidden=landscape;
 for(UIButton*b in self.buttons)b.hidden=YES;
 void(^place)(NSUInteger,CGFloat,CGFloat,CGFloat,CGFloat)=^(NSUInteger i,CGFloat px,CGFloat py,CGFloat bw,CGFloat bh){UIButton*b=self.buttons[i];b.hidden=NO;b.frame=CGRectMake(x+px,y+py,bw,bh);};
 CGFloat d=MIN(54,landscape?h*.16:w*.16),cx=landscape?w*.16:w*.5,cy=landscape?h*.46:h*.35;
 place(12,cx-d/2,cy-d*1.5,d,d);place(13,cx-d/2,cy+d*.5,d,d);place(14,cx-d*1.5,cy-d/2,d,d);place(15,cx+d*.5,cy-d/2,d,d);
 if(landscape){
  CGFloat fx=w*.84,fy=h*.49;place(3,fx-d/2,fy-d*1.5,d,d);place(0,fx-d/2,fy+d*.5,d,d);place(2,fx-d*1.5,fy-d/2,d,d);place(1,fx+d*.5,fy-d/2,d,d);
  for(NSUInteger i=4;i<8;i++)place(i,i%2==0?w*.24:w*.67,(i<6?0:1)*44+52,74,38);
  place(8,w*.42,h*.72,60,38);place(9,w*.53,h*.72,60,38);place(10,w*.31,h*.87,45,32);place(11,w*.64,h*.87,45,32);
  place(20,w*.29,h*.48,d*1.6,d*1.6);place(21,w*.59,h*.48,d*1.6,d*1.6);
 }else{
  place(22,cx-d/2,cy-d/2,d,d);
  for(NSUInteger i=0;i<4;i++)place(16+i,16+(i%2)*(w/2),h*.54+(i/2)*h*.12,w/2-32,h*.1);
  place(8,20,h*.83,w*.4,44);place(9,w*.55,h*.83,w*.4-20,44);
 }
 self.preview.frame=self.bounds;self.scanner.frame=self.bounds;
}
-(void)down:(UIButton*)b{if(b.tag<16){[self.held addObject:@(b.tag)];b.backgroundColor=[UIColor colorWithWhite:.8 alpha:.65];}if(!self.landscape&&b.tag>=12&&b.tag<=15){if(b.tag==12||b.tag==14)self.selection=(self.selection+3)%4;else self.selection=(self.selection+1)%4;[self highlight];}}
-(void)highlight{for(NSUInteger i=0;i<4;i++)self.buttons[16+i].layer.borderWidth=i==self.selection?3:1;}
-(void)cancel:(UIButton*)b{[self.held removeObject:@(b.tag)];b.backgroundColor=[UIColor colorWithWhite:.08 alpha:.65];}
-(void)up:(UIButton*)b{[self cancel:b];if(b.tag==100){[self disconnect];if(self.onExit)self.onExit();return;}if(b.tag==101){[self pairMenu];return;}if(!self.landscape&&(b.tag==22||b.tag>=16&&b.tag<20)){NSUInteger action=b.tag==22?self.selection:b.tag-16;[self command:@[@"rewind",@"stop",@"play",@"record"][action]];}}
-(void)stickPan:(UIPanGestureRecognizer*)pan{
 CGPoint p=[pan translationInView:pan.view];CGFloat radius=pan.view.bounds.size.width*.5;
 BOOL ended=pan.state==UIGestureRecognizerStateEnded||pan.state==UIGestureRecognizerStateCancelled||pan.state==UIGestureRecognizerStateFailed;
 CGPoint value=ended?CGPointZero:CGPointMake(fmax(-1,fmin(1,p.x/radius)),fmax(-1,fmin(1,p.y/radius)));
 if(pan.view.tag==20)self.left=value;else self.right=value;
}
-(UIViewController*)controller{UIResponder*r=self;while(r&&![r isKindOfClass:UIViewController.class])r=r.nextResponder;return(id)r;}
-(void)pairMenu{UIAlertController*a=[UIAlertController alertControllerWithTitle:@"Connect to Mirror" message:@"On the desktop pause menu, choose Pair phone remote." preferredStyle:UIAlertControllerStyleAlert];[a addAction:[UIAlertAction actionWithTitle:@"Scan QR code" style:0 handler:^(UIAlertAction*x){[self scan];}]];[a addAction:[UIAlertAction actionWithTitle:@"Enter pairing link" style:0 handler:^(UIAlertAction*x){[self manual];}]];[a addAction:[UIAlertAction actionWithTitle:@"Cancel" style:1 handler:nil]];[[self controller]presentViewController:a animated:YES completion:nil];}
-(void)manual{UIAlertController*a=[UIAlertController alertControllerWithTitle:@"Pairing link" message:nil preferredStyle:1];[a addTextFieldWithConfigurationHandler:^(UITextField*f){f.placeholder=@"http://192.168.1.2:18741/#…";f.autocapitalizationType=UITextAutocapitalizationTypeNone;f.autocorrectionType=UITextAutocorrectionTypeNo;}];[a addAction:[UIAlertAction actionWithTitle:@"Connect" style:0 handler:^(UIAlertAction*x){[self pair:a.textFields.firstObject.text];}]];[a addAction:[UIAlertAction actionWithTitle:@"Cancel" style:1 handler:nil]];[[self controller]presentViewController:a animated:YES completion:nil];}
-(void)pair:(NSString*)text{NSURLComponents*c=[NSURLComponents componentsWithString:text];NSString*secret=c.fragment;if(!WWIsLocalRemoteLink(text)){self.status.text=@"USE A LOCAL NETWORK PAIRING LINK";return;}[self.session invalidateAndCancel];self.session=[NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.ephemeralSessionConfiguration delegate:self delegateQueue:NSOperationQueue.mainQueue];self.generation++;self.polling=self.sending=NO;c.fragment=nil;c.path=@"/";c.query=nil;self.endpoint=c.URL;self.secret=secret;self.status.text=@"CONNECTING…";}
// A paired LAN server must not redirect its bearer token or traffic online.
-(void)URLSession:(NSURLSession*)session task:(NSURLSessionTask*)task willPerformHTTPRedirection:(NSHTTPURLResponse*)response newRequest:(NSURLRequest*)request completionHandler:(void (^)(NSURLRequest *))completionHandler { completionHandler(nil); }
-(void)request:(NSString*)path body:(NSDictionary*)body completion:(void(^)(NSDictionary*,NSError*))completion{
 if(!self.endpoint){completion(nil,[NSError errorWithDomain:@"Mirror" code:1 userInfo:nil]);return;}
 NSMutableURLRequest*r=[NSMutableURLRequest requestWithURL:[NSURL URLWithString:path relativeToURL:self.endpoint]];r.timeoutInterval=2;[r setValue:[@"Bearer " stringByAppendingString:self.secret] forHTTPHeaderField:@"Authorization"];if(body){r.HTTPMethod=@"POST";[r setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];r.HTTPBody=[NSJSONSerialization dataWithJSONObject:body options:0 error:nil];}NSUInteger generation=self.generation;
 [[self.session dataTaskWithRequest:r completionHandler:^(NSData*d,NSURLResponse*r,NSError*e){NSDictionary*v=d?[NSJSONSerialization JSONObjectWithData:d options:0 error:nil]:nil;dispatch_async(dispatch_get_main_queue(),^{if(generation!=self.generation)return;completion([v isKindOfClass:NSDictionary.class]?v:nil,e);});}]resume];
}
-(void)tick{if(!self.endpoint||self.polling||UIApplication.sharedApplication.applicationState!=UIApplicationStateActive)return;self.polling=YES;[self request:@"status" body:nil completion:^(NSDictionary*v,NSError*e){self.polling=NO;self.connected=v!=nil&&!v[@"error"]&&v[@"available"]!=nil;NSDictionary*t=[v[@"transport"]isKindOfClass:NSDictionary.class]?v[@"transport"]:@{};self.status.text=!self.connected?@"DISCONNECTED — TAP PAIR":[t[@"recording"]boolValue]?@"● RECORDING":[t[@"playing"]boolValue]?@"PLAYING":@"CONNECTED";double rate=[t[@"sample_rate"]doubleValue],seconds=rate>0?[t[@"position_frame"]doubleValue]/rate:0;self.clock.text=[NSString stringWithFormat:@"%02d:%04.1f",(int)(seconds/60),fmod(seconds,60)];if(!self.connected){self.left=self.right=CGPointZero;[self.held removeAllObjects];} }];
 if(!self.sending){self.sending=YES;NSMutableArray*b=[NSMutableArray new];for(int i=0;i<16;i++)[b addObject:@(self.landscape&&[self.held containsObject:@(i)])];NSDictionary*p=@{@"left":@[@(self.left.x),@(self.left.y)],@"right":@[@(self.right.x),@(self.right.y)],@"buttons":b};[self request:@"controller" body:p completion:^(NSDictionary*v,NSError*e){self.sending=NO;}];}}
-(void)command:(NSString*)action{if(!self.connected){self.status.text=@"PAIR WITH DESKTOP FIRST";return;}[self request:@"command" body:@{@"action":action} completion:^(NSDictionary*v,NSError*e){if(![v[@"ok"]boolValue])self.status.text=v[@"error"]?:@"COMMAND NOT ACKNOWLEDGED";}];}
-(void)background{self.connected=NO;self.left=self.right=CGPointZero;[self.held removeAllObjects];}
-(void)disconnect{[self background];if(self.endpoint){NSMutableURLRequest*r=[NSMutableURLRequest requestWithURL:[NSURL URLWithString:@"controller" relativeToURL:self.endpoint]];r.HTTPMethod=@"POST";r.timeoutInterval=.5;[r setValue:[@"Bearer " stringByAppendingString:self.secret] forHTTPHeaderField:@"Authorization"];r.HTTPBody=[NSJSONSerialization dataWithJSONObject:@{@"left":@[@0,@0],@"right":@[@0,@0],@"buttons":@[@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO,@NO]} options:0 error:nil];[[self.session dataTaskWithRequest:r]resume];}[self.timer invalidate];self.timer=nil;[self.session invalidateAndCancel];AVCaptureSession*camera=self.camera;dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{[camera stopRunning];});self.camera=nil;[[NSNotificationCenter defaultCenter]removeObserver:self];}
-(void)scan{[AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted){dispatch_async(dispatch_get_main_queue(),^{if(!granted){self.status.text=@"CAMERA DENIED — ENTER LINK";return;}self.camera=[AVCaptureSession new];NSError*error=nil;AVCaptureDeviceInput*input=[AVCaptureDeviceInput deviceInputWithDevice:[AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo] error:&error];if(!input||![self.camera canAddInput:input]){self.status.text=@"CAMERA UNAVAILABLE";return;}[self.camera addInput:input];AVCaptureMetadataOutput*out=[AVCaptureMetadataOutput new];[self.camera addOutput:out];[out setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];out.metadataObjectTypes=@[AVMetadataObjectTypeQRCode];self.scanner=[[UIView alloc]initWithFrame:self.bounds];[self addSubview:self.scanner];self.preview=[AVCaptureVideoPreviewLayer layerWithSession:self.camera];self.preview.frame=self.bounds;self.preview.videoGravity=AVLayerVideoGravityResizeAspectFill;[self.scanner.layer addSublayer:self.preview];UIButton*cancel=[self button:@"Cancel scan" tag:102];cancel.frame=CGRectMake(24,64,150,48);[cancel removeTarget:nil action:NULL forControlEvents:UIControlEventAllEvents];[cancel addTarget:self action:@selector(stopScan) forControlEvents:UIControlEventTouchUpInside];[self.scanner addSubview:cancel];AVCaptureSession*camera=self.camera;dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{[camera startRunning];});});}];}
-(void)stopScan{AVCaptureSession*camera=self.camera;dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{[camera stopRunning];});[self.scanner removeFromSuperview];self.scanner=nil;self.camera=nil;}
-(void)captureOutput:(AVCaptureOutput*)output didOutputMetadataObjects:(NSArray<__kindof AVMetadataObject*>*)objects fromConnection:(AVCaptureConnection*)connection{for(AVMetadataMachineReadableCodeObject*object in objects)if(object.stringValue){NSString*text=object.stringValue;[self stopScan];[self pair:text];break;}}
@end
