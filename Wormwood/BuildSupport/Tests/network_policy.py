#!/usr/bin/env python3
"""Bounded tests of production local-network policy; no sockets or app launch."""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]

def function(path, signature):
    text = (ROOT / path).read_text()
    start = text.index(signature)
    opening = text.index('{', start)
    depth = 0
    for end in range(opening, len(text)):
        if text[end] == '{': depth += 1
        elif text[end] == '}':
            depth -= 1
            if depth == 0: return text[start:end + 1]
    raise AssertionError(signature)

with tempfile.TemporaryDirectory(prefix='mirror-network-policy-') as temporary:
    temp = Path(temporary)
    rust = '\n'.join([
        'const PRODUCTION_ORIGIN: &str = "https://api.prismals.net";',
        function('Workstation/SessionRelay.rs', 'fn automatic_origin('),
        function('Workstation/RemoteControl.rs', 'fn local_peer('),
        '#[test]\n' + function('Workstation/SessionRelay.rs', 'fn environment_cannot_enable_unattended_internet('),
        '#[test]\n' + function('Workstation/RemoteControl.rs', 'fn local_host_accepts_only_local_address_scopes('),
    ])
    (temp / 'policy.rs').write_text(rust)
    subprocess.run(['rustc', '--edition=2024', '--test', str(temp/'policy.rs'), '-o', str(temp/'policy')], check=True)
    subprocess.run([str(temp/'policy')], check=True)
    fixture = temp / 'local.m'
    fixture.write_text(r'''#import <Foundation/Foundation.h>
#import "LocalProjectSync.h"
int main(void) { @autoreleasepool {
 NSString *key=[@"" stringByPaddingToLength:48 withString:@"a" startingAtIndex:0];
 for (NSString *host in @[@"127.0.0.1",@"10.2.3.4",@"172.16.0.1",@"172.31.255.1",@"192.168.1.2",@"169.254.2.3"])
  NSCAssert(WWIsLocalRemoteLink([NSString stringWithFormat:@"http://%@:18741/#%@",host,key]), @"LAN host rejected");
 for (NSString *host in @[@"example.com",@"127.0.0.1.example.com",@"8.8.8.8",@"172.15.0.1",@"172.32.0.1",@"0.0.0.0",@"224.0.0.1"])
  NSCAssert(!WWIsLocalRemoteLink([NSString stringWithFormat:@"http://%@:18741/#%@",host,key]), @"Nonlocal host accepted");
 for (NSString *url in @[@"http://user:pass@127.0.0.1:18741/#%@",@"http://127.0.0.1:0/#%@",@"http://127.0.0.1:65536/#%@",@"http://127.0.0.1:18741/elsewhere#%@",@"http://127.0.0.1:18741/?next=example.com#%@",@"https://127.0.0.1:18741/#%@"])
  NSCAssert(!WWIsLocalRemoteLink([NSString stringWithFormat:url,key]), @"Malformed link accepted");
 NSCAssert(!WWIsLocalRemoteLink(@"http://127.0.0.1:18741/#short"),@"Short token accepted");
 NSCAssert(!WWIsLocalRemoteLink(@"http://127.0.0.1:18741/#ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ"),@"Invalid token accepted");
 puts("Native local pairing policy passed");
} }
''')
    subprocess.run(['clang','-fobjc-arc','-fblocks','-I',str(ROOT/'Platform'),str(fixture),str(ROOT/'Platform/LocalProjectSync.m'),'-framework','Foundation','-framework','Network','-framework','Security','-o',str(temp/'local')],check=True)
    subprocess.run([str(temp/'local')],check=True)
