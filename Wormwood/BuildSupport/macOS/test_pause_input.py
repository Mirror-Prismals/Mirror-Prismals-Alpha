"""Compile the production Cocoa key packet helper and verify its JSON types."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]

@unittest.skipUnless(sys.platform == 'darwin', 'Cocoa input adapter is macOS only')
class PauseInputTests(unittest.TestCase):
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
  return 0;
} }
''')
            subprocess.run(['xcrun','clang','-fobjc-arc','-I',str(ROOT/'Render'),str(source),'-framework','Foundation','-framework','CoreFoundation','-o',str(binary)],check=True,capture_output=True)
            subprocess.run([str(binary)],check=True)

if __name__ == '__main__':
    unittest.main()
