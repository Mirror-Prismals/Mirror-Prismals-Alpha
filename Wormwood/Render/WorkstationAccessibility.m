// Native semantic controls for the custom-rendered DAW. No audio-thread work.
#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>
extern bool ww_accessibility_press(double x,double y);
@interface WWAccessibleControl:NSAccessibilityElement
@property(nonatomic,weak) NSView *owner;
@property(nonatomic,strong) NSDictionary *spec;
@end
@implementation WWAccessibleControl
-(NSRect)accessibilityFrame {NSArray *v=self.spec[@"rect"];if(v.count!=4||!self.owner.window)return NSZeroRect;NSRect r=NSMakeRect([v[0]doubleValue],[v[1]doubleValue],[v[2]doubleValue],[v[3]doubleValue]);return [self.owner.window convertRectToScreen:[self.owner convertRect:r toView:nil]];}
-(id)accessibilityParent{return self.owner;}
-(NSString*)accessibilityLabel{NSString *label=self.spec[@"label"]?:@"";return ([label hasPrefix:@"[x] "]||[label hasPrefix:@"[ ] "])?[label substringFromIndex:4]:label;}
-(NSString*)accessibilityRole {NSString *role=self.spec[@"role"];if([self.spec[@"label"]hasPrefix:@"[x] "]||[self.spec[@"label"]hasPrefix:@"[ ] "])return NSAccessibilityCheckBoxRole;return [role isEqual:@"slider"]?NSAccessibilitySliderRole:[role isEqual:@"text"]?NSAccessibilityStaticTextRole:NSAccessibilityButtonRole;}
-(id)accessibilityValue {if([self.spec[@"label"]hasPrefix:@"[x] "])return @1;if([self.spec[@"label"]hasPrefix:@"[ ] "])return @0;return [self.spec[@"role"]isEqual:@"slider"]?self.spec[@"value"]:nil;}
-(BOOL)isAccessibilityEnabled{return self.spec[@"enabled"]==nil||[self.spec[@"enabled"]boolValue];}
-(BOOL)isAccessibilityElement{return YES;}
-(BOOL)accessibilityPerformPress {if([self.spec[@"role"]isEqual:@"slider"])return YES;if([self.spec[@"role"]isEqual:@"text"]||!self.isAccessibilityEnabled)return NO;NSArray *r=self.spec[@"rect"];return ww_accessibility_press([r[0]doubleValue]+[r[2]doubleValue]*.5,[r[1]doubleValue]+[r[3]doubleValue]*.5);}
-(BOOL)adjust:(double)delta {if(![self.spec[@"role"]isEqual:@"slider"])return NO;NSArray *r=self.spec[@"rect"];double v=fmax(0.,fmin(1.,[self.spec[@"value"]doubleValue]+delta));BOOL horizontal=[self.spec[@"horizontal"]boolValue];double x=[r[0]doubleValue]+(horizontal?.5+fmax(0.,[r[2]doubleValue]-1.)*v:[r[2]doubleValue]*.5);double y=[r[1]doubleValue]+(horizontal?[r[3]doubleValue]*.5:.5+fmax(0.,[r[3]doubleValue]-1.)*(1.-v));BOOL accepted=ww_accessibility_press(x,y);if(accepted){NSMutableDictionary *next=[self.spec mutableCopy];next[@"value"]=@(v);self.spec=next;NSAccessibilityPostNotification(self,NSAccessibilityValueChangedNotification);}return accepted;}
-(BOOL)accessibilityPerformIncrement{return [self adjust:.05];}
-(BOOL)accessibilityPerformDecrement{return [self adjust:-.05];}
@end
@interface WWAccessibilityController:NSObject
@property(nonatomic,weak) NSView *view;
@property(nonatomic,strong) NSMutableDictionary *cache;
@property(nonatomic,strong) NSArray<WWAccessibleControl*> *items;
@property(nonatomic,strong) id monitor;
@property(nonatomic,strong) CAShapeLayer *focusRing;
@property(nonatomic,strong) NSSpeechSynthesizer *speech;
@property(nonatomic,strong) NSDictionary *config;
@property(nonatomic,copy) NSString *focusID,*signature,*hoverID;
@property(nonatomic) NSUInteger hoverGeneration;
@end
@implementation WWAccessibilityController
-(void)dealloc{if(_monitor)[NSEvent removeMonitor:_monitor];[_speech stopSpeaking];}
-(void)focus:(WWAccessibleControl*)item {
 for(WWAccessibleControl *old in self.items)[old setAccessibilityFocused:NO];
 self.focusID=item.spec[@"id"];NSArray *r=item.spec[@"rect"];CGPathRef path=CGPathCreateWithRect(NSMakeRect([r[0]doubleValue],[r[1]doubleValue],[r[2]doubleValue],[r[3]doubleValue]),NULL);self.focusRing.path=path;CGPathRelease(path);
 self.focusRing.hidden=NO;[item setAccessibilityFocused:YES];
 if([self.config[@"reader"]boolValue])NSAccessibilityPostNotification(item,NSAccessibilityFocusedUIElementChangedNotification);
 if([self.config[@"speech"]boolValue]&&![NSWorkspace.sharedWorkspace isVoiceOverEnabled]){
  [self.speech stopSpeaking];NSString *language=[self.config[@"language"]isKindOfClass:NSString.class]?self.config[@"language"]:@"en";
  NSString *wanted=[language isEqual:@"yue-Hant"]?@"zh_HK":[language isEqual:@"zh-Hans"]?@"zh_CN":[language stringByReplacingOccurrencesOfString:@"-" withString:@"_"];
  NSString *choice=nil,*fallback=nil;for(NSString *voice in NSSpeechSynthesizer.availableVoices){NSDictionary *attributes=[NSSpeechSynthesizer attributesForVoice:voice];NSString *locale=attributes[NSVoiceLocaleIdentifier];if([locale hasPrefix:wanted]){choice=voice;break;}if(!fallback&&[locale hasPrefix:[[wanted componentsSeparatedByString:@"_"]firstObject]])fallback=voice;}[self.speech setVoice:choice?:fallback];
  [self.speech startSpeakingString:item.accessibilityLabel];
 }
}
// Pointer exploration never moves keyboard focus or activates the control.
-(WWAccessibleControl*)controlAt:(NSPoint)point {
 WWAccessibleControl *best=nil;double area=DBL_MAX;
 for(WWAccessibleControl *item in self.items){NSArray *r=item.spec[@"rect"];NSRect rect=NSMakeRect([r[0]doubleValue],[r[1]doubleValue],[r[2]doubleValue],[r[3]doubleValue]);
  if(NSPointInRect(point,rect)){double candidate=rect.size.width*rect.size.height;if(!best||(![item.spec[@"role"]isEqual:@"text"]&&[best.spec[@"role"]isEqual:@"text"])||([item.spec[@"role"]isEqual:best.spec[@"role"]]&&candidate<area)){best=item;area=candidate;}}
 }return best;
}
-(void)announceHover:(WWAccessibleControl*)item {
 NSString *value=[item.spec[@"role"]isEqual:@"slider"]?[NSString stringWithFormat:@", %.0f percent",[item.spec[@"value"]doubleValue]*100.]:@"";
 if([item.accessibilityRole isEqual:NSAccessibilityCheckBoxRole])value=[item.accessibilityValue boolValue]?@", checked":@", unchecked";
 NSString *message=[NSString stringWithFormat:@"%@%@%@",item.accessibilityLabel,value,item.isAccessibilityEnabled?@"":@", unavailable"];
 if([self.config[@"reader"]boolValue]&&NSWorkspace.sharedWorkspace.isVoiceOverEnabled)
  NSAccessibilityPostNotificationWithUserInfo(self.view,NSAccessibilityAnnouncementRequestedNotification,@{NSAccessibilityAnnouncementKey:message,NSAccessibilityPriorityKey:@(NSAccessibilityPriorityMedium)});
 else if([self.config[@"speech"]boolValue]&&!NSWorkspace.sharedWorkspace.isVoiceOverEnabled){[self.speech stopSpeaking];[self.speech startSpeakingString:message];}
}
-(void)pointer:(NSPoint)point {
 WWAccessibleControl *item=([self.config[@"reader"]boolValue]||[self.config[@"speech"]boolValue])?[self controlAt:point]:nil;
 NSString *key=item.spec[@"id"];if((!key&&!self.hoverID)||[key isEqual:self.hoverID])return;
 self.hoverID=key;NSUInteger generation=++self.hoverGeneration;if(!item)return;
 __weak WWAccessibilityController *weak=self;
 dispatch_after(dispatch_time(DISPATCH_TIME_NOW,(int64_t)(.18*NSEC_PER_SEC)),dispatch_get_main_queue(),^{WWAccessibilityController *c=weak;if(c&&c.hoverGeneration==generation&&c.view.window.isKeyWindow&&!c.view.hidden){WWAccessibleControl *current=c.cache[key];if(current&&([c.config[@"reader"]boolValue]||[c.config[@"speech"]boolValue]))[c announceHover:current];}});
}
-(void)update:(NSDictionary*)payload {
 self.config=[payload[@"accessibility_config"]isKindOfClass:NSDictionary.class]?payload[@"accessibility_config"]:@{};NSMutableArray *items=[NSMutableArray new];NSMutableSet *keys=[NSMutableSet new];
 // The accessibility tree and VoiceOver operate without a separate voice.
 // Initialize the optional speech service only when spoken guidance is enabled.
 if([self.config[@"speech"]boolValue]&&!self.speech)self.speech=[NSSpeechSynthesizer new];
 NSArray *groups=[payload[@"groups"]isKindOfClass:NSArray.class]?payload[@"groups"]:@[];
 NSUInteger groupIndex=0;for(NSDictionary *group in groups){
  if(![group isKindOfClass:NSDictionary.class])continue;
  NSUInteger groupID=groupIndex++;if([group[@"accessibility_hidden"]isKindOfClass:NSNumber.class]&&[group[@"accessibility_hidden"]boolValue])continue;
  NSArray *elements=[group[@"accessibility"]isKindOfClass:NSArray.class]?group[@"accessibility"]:@[];
  NSMutableArray *nodes=[NSMutableArray arrayWithArray:elements];
  NSArray *labels=[group[@"labels"]isKindOfClass:NSArray.class]?group[@"labels"]:@[];
  NSUInteger n=0;for(NSDictionary *label in labels){if(![label isKindOfClass:NSDictionary.class])continue;NSString *text=[label[@"text"]isKindOfClass:NSString.class]?label[@"text"]:@"";if(text.length){BOOL duplicate=NO;for(NSDictionary *node in nodes)if([node isKindOfClass:NSDictionary.class]&&[node[@"label"]isEqual:text]){duplicate=YES;break;}if(!duplicate)[nodes addObject:@{@"id":[NSString stringWithFormat:@"read-%lu-%lu-%@",(unsigned long)groupID,(unsigned long)n,text],@"label":text,@"rect":label[@"rect"],@"role":@"text"}];}n++;}
  for(NSDictionary *node in nodes){if(![node isKindOfClass:NSDictionary.class])continue;NSArray *r=node[@"rect"];if(![r isKindOfClass:NSArray.class]||r.count!=4||[r[0]doubleValue]<0||[r[1]doubleValue]<0||[r[2]doubleValue]<=0||[r[3]doubleValue]<=0)continue;
   NSString *key=node[@"id"];if(![key isKindOfClass:NSString.class]||items.count>=1024)continue;
   WWAccessibleControl *item=self.cache[key];if(!item){item=[WWAccessibleControl new];item.owner=self.view;self.cache[key]=item;}item.spec=node;[items addObject:item];[keys addObject:key];
  }
 }
 for(NSString *key in self.cache.allKeys)if(![keys containsObject:key])[self.cache removeObjectForKey:key];
 NSMutableArray *identity=[NSMutableArray new];for(WWAccessibleControl *item in items)[identity addObject:@[item.spec[@"id"],item.spec[@"label"]]];NSString *signature=[NSString stringWithFormat:@"%@:%@",self.config[@"reader"],identity.description];BOOL changed=![self.signature isEqual:signature];self.signature=signature;
 self.items=items;[self.view setAccessibilityElement:NO];[self.view setAccessibilityRole:NSAccessibilityGroupRole];[self.view setAccessibilityLabel:@"Wormwood"];[self.view setAccessibilityChildren:[self.config[@"reader"]boolValue]?items:@[]];
 if(![self.config[@"keyboard"]boolValue]){self.focusID=nil;self.focusRing.hidden=YES;}
 if(self.hoverID&&!self.cache[self.hoverID]){self.hoverID=nil;self.hoverGeneration++;}
 if(!items.count){[self.speech stopSpeaking];self.focusRing.hidden=YES;}
 if(changed)NSAccessibilityPostNotification(self.view,NSAccessibilityLayoutChangedNotification);
 if(changed&&!self.focusID&&[self.config[@"keyboard"]boolValue]&&[self.config[@"reader"]boolValue]&&[NSWorkspace.sharedWorkspace isVoiceOverEnabled]){for(WWAccessibleControl *item in items)if(![item.spec[@"role"]isEqual:@"text"]){[self focus:item];break;}}
 if(self.focusID){WWAccessibleControl *focused=self.cache[self.focusID];if(!focused){self.focusID=nil;self.focusRing.hidden=YES;}else{NSArray *r=focused.spec[@"rect"];CGPathRef path=CGPathCreateWithRect(NSMakeRect([r[0]doubleValue],[r[1]doubleValue],[r[2]doubleValue],[r[3]doubleValue]),NULL);self.focusRing.path=path;CGPathRelease(path);}}
}
-(NSEvent*)event:(NSEvent*)event {
 if(event.type==NSEventTypeMouseMoved||event.type==NSEventTypeLeftMouseDragged){if(event.window==self.view.window&&!self.view.hidden)[self pointer:[self.view convertPoint:event.locationInWindow fromView:nil]];return event;}
 NSEventModifierFlags modifiers=event.modifierFlags;
 if(self.view.hidden||event.window!=self.view.window||![self.config[@"keyboard"]boolValue]||modifiers&(NSEventModifierFlagOption|NSEventModifierFlagCommand)||[self.view.window.firstResponder isKindOfClass:NSTextView.class])return event;
 // Plain Tab is a DAW shortcut (piano roll/timeline), including with reader
 // support enabled. Control-Tab cycles the semantic controls instead.
 if(event.keyCode==48){if(!(modifiers&NSEventModifierFlagControl)){self.focusID=nil;self.focusRing.hidden=YES;return event;}NSMutableArray<WWAccessibleControl*> *controls=[NSMutableArray new];for(WWAccessibleControl *item in self.items)if(![item.spec[@"role"]isEqual:@"text"])[controls addObject:item];if(!controls.count)return event;NSInteger current=-1;for(NSUInteger i=0;i<controls.count;i++)if([controls[i].spec[@"id"]isEqual:self.focusID]){current=i;break;}BOOL reverse=(modifiers&NSEventModifierFlagShift)!=0;NSInteger next=current<0?(reverse?(NSInteger)controls.count-1:0):(current+(reverse?-1:1)+(NSInteger)controls.count)%(NSInteger)controls.count;[self focus:controls[next]];return nil;}
 if(modifiers&NSEventModifierFlagControl)return event;
 WWAccessibleControl *focused=self.focusID?self.cache[self.focusID]:nil;if(focused){if(event.keyCode==36||event.keyCode==49){[focused accessibilityPerformPress];return nil;}if([focused.spec[@"role"]isEqual:@"slider"]){if(event.keyCode==123||event.keyCode==125){[focused accessibilityPerformDecrement];return nil;}if(event.keyCode==124||event.keyCode==126){[focused accessibilityPerformIncrement];return nil;}}}
 if(event.keyCode!=48){self.focusID=nil;self.focusRing.hidden=YES;}return event;
}
@end
static void WWUpdateAccessibilityImpl(NSView *view,NSDictionary *payload){
 static char key;WWAccessibilityController *controller=objc_getAssociatedObject(view,&key);
 if(!controller){controller=[WWAccessibilityController new];controller.view=view;controller.cache=[NSMutableDictionary new];controller.focusRing=[CAShapeLayer layer];controller.focusRing.fillColor=NSColor.clearColor.CGColor;controller.focusRing.strokeColor=NSColor.systemYellowColor.CGColor;controller.focusRing.lineWidth=3;controller.focusRing.hidden=YES;[view.layer addSublayer:controller.focusRing];__weak WWAccessibilityController *weak=controller;controller.monitor=[NSEvent addLocalMonitorForEventsMatchingMask:(NSEventMaskKeyDown|NSEventMaskMouseMoved|NSEventMaskLeftMouseDragged) handler:^NSEvent*(NSEvent *event){@try{return weak?[weak event:event]:event;}@catch(NSException *error){fprintf(stderr,"Wormwood accessibility input: %s\n",error.reason.UTF8String);return event;}}];objc_setAssociatedObject(view,&key,controller,OBJC_ASSOCIATION_RETAIN_NONATOMIC);}
 view.window.acceptsMouseMovedEvents=YES;
 [controller update:payload?:@{@"groups":@[]}];
}

// Objective-C exceptions must never unwind across the Rust render boundary.
static void WWUpdateAccessibility(NSView *view,NSDictionary *payload){
 @try{WWUpdateAccessibilityImpl(view,payload);}
 @catch(NSException *error){
  fprintf(stderr,"Wormwood accessibility: %s: %s\n",error.name.UTF8String,error.reason.UTF8String);
  [view setAccessibilityChildren:@[]];
 }
}
