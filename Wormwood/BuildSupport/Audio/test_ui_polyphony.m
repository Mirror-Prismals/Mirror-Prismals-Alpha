// Offline production AVAudioEngine test: never opens hardware output or a window.
#import "../../Render/TitleMusic.m"
#include <assert.h>
int main(){@autoreleasepool{
 MirrorOnboardingAudio *audio=[MirrorOnboardingAudio new];audio.active=YES;[audio prepareCueEngine];
 assert(audio.voices.count==64);
 AVAudioFormat *format=[[AVAudioFormat alloc]initStandardFormatWithSampleRate:48000 channels:2];NSError *error=nil;
 assert([audio.engine enableManualRenderingMode:AVAudioEngineManualRenderingModeOffline format:format maximumFrameCount:256 error:&error]);
 assert([audio.engine startAndReturnError:&error]);
 NSMutableArray *samples=[NSMutableArray new];for(int i=0;i<2048;i++)[samples addObject:@0.1];
 NSDictionary *command=@{@"pcm":samples,@"gain":@1};
 assert([audio command:command]);
 AVAudioPCMBuffer *out=[[AVAudioPCMBuffer alloc]initWithPCMFormat:format frameCapacity:256];
 for(int i=0;i<2;i++)assert([audio.engine renderOffline:256 toBuffer:out error:&error]==AVAudioEngineManualRenderingStatusSuccess);
 float first=out.floatChannelData[0][200];
 assert([audio command:command]);
 assert([audio.engine renderOffline:256 toBuffer:out error:&error]==AVAudioEngineManualRenderingStatusSuccess);
 float overlap=out.floatChannelData[0][200];
 assert(first>.09&&first<.11);assert(overlap>.19&&overlap<.21);
 for(int i=0;i<8;i++)assert([audio.engine renderOffline:256 toBuffer:out error:&error]==AVAudioEngineManualRenderingStatusSuccess);
 assert(fabs(out.floatChannelData[0][200])<1e-6);
 [audio command:@{@"onboarding":@NO}];assert(!audio.engine&&audio.voices.count==0);
 printf("PASS production AVAudioEngine independent voices: single %.3f / overlap %.3f; silence after tails; teardown\n",first,overlap);
}}
