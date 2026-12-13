"""Exercise independent keyboard navigation and debounced pointer exploration."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]

@unittest.skipUnless(sys.platform == 'darwin', 'Cocoa input adapter is macOS only')
class WorkstationAccessibilityTests(unittest.TestCase):
    def test_independent_keyboard_navigation_and_pointer_announcements(self):
        with tempfile.TemporaryDirectory(prefix='mirror-accessibility-') as folder:
            source = Path(folder) / 'event.m'
            binary = Path(folder) / 'event'
            source.write_text(r'''#import "WorkstationAccessibility.m"
bool ww_accessibility_press(double x,double y){ return true; }
@interface HoverFixture:WWAccessibilityController
@property(nonatomic) NSUInteger announcements;
@end
@implementation HoverFixture
-(void)announceHover:(WWAccessibleControl*)item{self.announcements++;}
@end
static BOOL fixtureKeyWindow(id self,SEL command){return YES;}
static NSWindow *testWindow;
static NSWindow *fixtureWindow(id self,SEL command){return testWindow;}
int main(void) { @autoreleasepool {
 [NSApplication sharedApplication];
 NSWindow *window=[[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,300,200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
 [window orderFront:nil];
 NSView *view=window.contentView;
 HoverFixture *c=[HoverFixture new]; c.view=view; c.config=@{@"reader":@NO,@"keyboard":@YES}; c.cache=[NSMutableDictionary new]; c.focusRing=[CAShapeLayer layer];
 WWAccessibleControl *item=[WWAccessibleControl new]; item.owner=view; item.spec=@{@"id":@"first",@"label":@"First",@"role":@"button",@"rect":@[@0,@0,@20,@20]}; c.items=@[item]; c.cache[@"first"]=item;
 NSEvent *(^tab)(NSEventModifierFlags)=^NSEvent *(NSEventModifierFlags flags){return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags timestamp:0 windowNumber:window.windowNumber context:nil characters:@"\t" charactersIgnoringModifiers:@"\t" isARepeat:NO keyCode:48];};
 NSEvent *plain=tab(0); testWindow=window; class_replaceMethod(object_getClass(plain),@selector(window),(IMP)fixtureWindow,"@@:"); if([c event:plain]!=plain) return 1;
 if([c event:tab(NSEventModifierFlagControl)]!=nil || ![c.focusID isEqual:@"first"]) return 2;
 plain=tab(0); if([c event:plain]!=plain || c.focusID!=nil) return 3;
 NSEvent *alt=tab(NSEventModifierFlagOption); if([c event:alt]!=alt) return 4;
 c.config=@{@"reader":@YES,@"keyboard":@NO}; NSEvent *disabled=tab(NSEventModifierFlagControl); if([c event:disabled]!=disabled) return 5;
 if([c controlAt:NSMakePoint(10,10)]!=item || [c controlAt:NSMakePoint(100,100)]!=nil) return 6;
 [c pointer:NSMakePoint(10,10)]; NSUInteger generation=c.hoverGeneration; [c pointer:NSMakePoint(11,11)]; if(c.hoverGeneration!=generation || c.focusID) return 7;
 [c pointer:NSMakePoint(100,100)]; if(c.hoverID || c.hoverGeneration==generation) return 8;
 class_replaceMethod(object_getClass(window),@selector(isKeyWindow),(IMP)fixtureKeyWindow,"B@:"); [c pointer:NSMakePoint(10,10)];
 [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.25]];
 if(c.announcements!=1 || c.focusID) return 9;
 [c pointer:NSMakePoint(11,11)]; [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.25]];
 if(c.announcements!=1) return 10;
 c.config=@{@"reader":@NO,@"keyboard":@NO,@"speech":@NO}; [c pointer:NSMakePoint(10,10)];
 if(c.hoverID) return 11;
 return 0;
} }
''')
            subprocess.run(['xcrun','clang','-fobjc-arc','-fblocks','-I',str(ROOT/'Render'),str(source),'-framework','Cocoa','-framework','QuartzCore','-o',str(binary)],check=True,capture_output=True)
            subprocess.run([str(binary)],check=True,timeout=20)

if __name__ == '__main__':
    unittest.main()
