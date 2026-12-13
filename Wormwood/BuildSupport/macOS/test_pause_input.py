"""Compile the production Cocoa key packet helper and verify its JSON types."""
from pathlib import Path
import subprocess
import json
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]

@unittest.skipUnless(sys.platform == 'darwin', 'Cocoa input adapter is macOS only')
class PauseInputTests(unittest.TestCase):
    def test_production_service_packet_serializes_launch_flags_as_booleans(self):
        # Use the actual packet producer with side-effect-free preference stubs.
        # This exercises Objective-C boxing and real process arguments together.
        production=(ROOT/'Render/PauseMenu.m').read_text()
        packet='size_t ww_pause_environment('+production.split('size_t ww_pause_environment(',1)[1].split('\nbool ww_pause_service',1)[0]
        with tempfile.TemporaryDirectory(prefix='mirror-pause-services-') as folder:
            source=Path(folder)/'services.m';binary=Path(folder)/'services'
            source.write_text(r'''#import "PauseInput.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
static double soundLevels[7]={1,1,1,1,1,1,1};
static uint32_t displayMode=1,cloudScale=1;
static BOOL savedNative=NO,activeNative=NO,reflectionWet=YES;
static void loadGraphics(void){} static void loadSound(void){}
static size_t pauseCopyJson(id packet,uint8_t*out,size_t capacity){
 NSData*data=[NSJSONSerialization dataWithJSONObject:packet options:0 error:nil];
 if(data.length>capacity)return SIZE_MAX;memcpy(out,data.bytes,data.length);return data.length;
}
'''+packet+r'''
int main(int argc,char**argv){@autoreleasepool{uint8_t bytes[4096];size_t n=ww_pause_environment(bytes,sizeof(bytes));if(n>sizeof(bytes))return 1;fwrite(bytes,1,n,stdout);return 0;}}
''')
            subprocess.run(['xcrun','clang','-fobjc-arc','-I',str(ROOT/'Render'),str(source),'-framework','Foundation','-o',str(binary)],check=True,capture_output=True)
            for args,expected in [([],False),(['--new-session','WebGPU'],True),(['--title','WebGPU'],True),(['--workstation','WebGPU'],False)]:
                result=subprocess.run([str(binary),*args],check=True,capture_output=True,text=True)
                packet=json.loads(result.stdout)
                for key in ['game_world','super_key','graphics','sound','hosting','remote_pairing','title_return','native_pixels','active_native_pixels','reflection_wet']:
                    self.assertIs(type(packet[key]),bool,key)
                self.assertEqual(packet['title_return'],expected)

    def test_key_flags_are_json_booleans_for_all_modifier_repeat_combinations(self):
        with tempfile.TemporaryDirectory(prefix='mirror-pause-input-') as folder:
            source = Path(folder)/'packet.m'
            binary = Path(folder)/'packet'
            source.write_text(r'''#import "PauseInput.h"
#import <CoreFoundation/CoreFoundation.h>
int main(void) { @autoreleasepool {
  for (int modifier=0; modifier<2; ++modifier) for (int repeat=0; repeat<2; ++repeat) {
    NSDictionary *p=WWPauseKeyPacket(@"escape", modifier != 0, repeat != 0);
    for (NSString *key in @[@"modified", @"repeat"])
      if (CFGetTypeID((__bridge CFTypeRef)p[key])!=CFBooleanGetTypeID()) return 1;
    NSData *data=[NSJSONSerialization dataWithJSONObject:p options:0 error:nil];
    NSDictionary *decoded=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if ([decoded[@"modified"] boolValue]!=(modifier!=0) || [decoded[@"repeat"] boolValue]!=(repeat!=0)) return 2;
  }
  NSArray *cases=@[@[],@[@"--title"],@[@"--new-session"],@[@"--title",@"--new-session"],@[@"--workstation"]];
  for (NSUInteger i=0;i<cases.count;++i) {
    NSNumber *flag=WWPauseTitleReturn(cases[i]);
    if(CFGetTypeID((__bridge CFTypeRef)flag)!=CFBooleanGetTypeID()) return 3;
    NSData *data=[NSJSONSerialization dataWithJSONObject:@{@"title_return":flag} options:0 error:nil];
    NSDictionary *decoded=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if([decoded[@"title_return"] boolValue]!=(i>=1 && i<=3)) return 4;
  }
  return 0;
} }
''')
            subprocess.run(['xcrun','clang','-fobjc-arc','-I',str(ROOT/'Render'),str(source),'-framework','Foundation','-framework','CoreFoundation','-o',str(binary)],check=True,capture_output=True)
            subprocess.run([str(binary)],check=True)

if __name__ == '__main__':
    unittest.main()
