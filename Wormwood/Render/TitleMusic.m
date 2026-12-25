#import <AVFoundation/AVFoundation.h>
#include <opus/opusfile.h>

// Decode ahead on a serial worker, keeping just two 250 ms stereo buffers.
// Completion handlers enqueue more work; the audio callback never reads files.
@interface MirrorTitleMusic : NSObject
@property(nonatomic,strong) AVAudioEngine *engine;
@property(nonatomic,strong) AVAudioPlayerNode *player;
@property(nonatomic,strong) AVAudioFormat *format;
@property(nonatomic) OggOpusFile *file;
@property(nonatomic,strong) dispatch_queue_t queue;
@property(nonatomic) NSUInteger generation;
@property(nonatomic,strong) NSArray<NSString *> *paths;
@property(nonatomic) NSUInteger index;
@end
@implementation MirrorTitleMusic
-(void)stop {
    self.generation++;
    [self.player stop]; [self.engine stop];
    self.player=nil; self.engine=nil; self.format=nil;
    if (self.file) { op_free(self.file); self.file=NULL; }
}
-(BOOL)enqueue:(NSUInteger)generation {
    if (generation!=self.generation || !self.file) return NO;
    const AVAudioFrameCount capacity=12000;
    AVAudioPCMBuffer *pcm=[[AVAudioPCMBuffer alloc] initWithPCMFormat:self.format frameCapacity:capacity];
    if (!pcm) return NO;
    float samples[2*5760]; AVAudioFrameCount filled=0;
    while (filled<capacity) {
        int n=op_read_float_stereo(self.file,samples,2*(int)MIN(5760,capacity-filled));
        if (n==0) {
            if (op_pcm_total(self.file,-1)<=0 || !self.paths.count) return NO;
            self.index=(self.index+1)%self.paths.count;
            op_free(self.file);self.file=op_open_file(self.paths[self.index].fileSystemRepresentation,NULL);
            if(!self.file)return NO;
            n=op_read_float_stereo(self.file,samples,2*(int)MIN(5760,capacity-filled));
        }
        if (n<=0) return NO;
        for (int i=0;i<n;i++) {
            pcm.floatChannelData[0][filled+i]=samples[2*i];
            pcm.floatChannelData[1][filled+i]=samples[2*i+1];
        }
        filled+=n;
    }
    pcm.frameLength=filled;
    [self.player scheduleBuffer:pcm completionHandler:^{
        dispatch_async(self.queue,^{
            if (generation==self.generation && ![self enqueue:generation]) [self stop];
        });
    }];
    return YES;
}
-(BOOL)start:(NSString *)path {
    if (self.file) return YES;
    self.file=op_open_file(path.fileSystemRepresentation,NULL);
    if (!self.file) return NO;
    self.engine=[AVAudioEngine new]; self.player=[AVAudioPlayerNode new];
    self.format=[[AVAudioFormat alloc] initStandardFormatWithSampleRate:48000 channels:2];
    @try {
        [self.engine attachNode:self.player];
        [self.engine connect:self.player to:self.engine.mainMixerNode format:self.format];
        self.player.volume=.55;
        if (![self enqueue:self.generation] || ![self enqueue:self.generation] || ![self.engine startAndReturnError:NULL]) { [self stop]; return NO; }
        [self.player play];
    } @catch (NSException *error) { [self stop]; return NO; }
    return YES;
}
@end
static bool ww_onboarding_audio_command(NSDictionary *command);
bool ww_title_music_playlist(const char *json) {
    static MirrorTitleMusic *music;
    static dispatch_once_t once;
    dispatch_once(&once,^{ music=[MirrorTitleMusic new]; music.queue=dispatch_queue_create("org.salamander.title.audio",DISPATCH_QUEUE_SERIAL); });
    NSData *data=json?[[NSString stringWithUTF8String:json] dataUsingEncoding:NSUTF8StringEncoding]:nil;
    id value=data?[NSJSONSerialization JSONObjectWithData:data options:0 error:NULL]:nil;
    if([value isKindOfClass:NSDictionary.class]){__block bool ok;dispatch_sync(music.queue,^{ok=ww_onboarding_audio_command(value);});return ok;}
    if (![value isKindOfClass:NSArray.class] || [value count]>16)return false;
    for(id path in value)if(![path isKindOfClass:NSString.class]||![path isAbsolutePath])return false;
    NSArray *paths=[value copy];
    __block BOOL started=YES;
    dispatch_sync(music.queue,^{
        [music stop];music.paths=paths;music.index=0;
        if(paths.count)started=[music start:paths[0]];
    });
    return started;
}

// Onboarding is UI audio: it must remain audible before the DAW device is ready.
// This adapter opens output only and never asks for microphone access.
@interface MirrorOnboardingAudio:NSObject
@property(atomic,strong) AVAudioPlayer *song;
@property(nonatomic,strong) AVAudioEngine *engine;
@property(nonatomic,strong) NSMutableArray<AVAudioPlayerNode *> *voices;
@property(nonatomic) NSUInteger nextVoice;
@property(nonatomic) BOOL active;
@end
@implementation MirrorOnboardingAudio
-(void)prepareCueEngine {
 AVAudioFormat *format=[[AVAudioFormat alloc]initStandardFormatWithSampleRate:48000 channels:2];
 if(!self.engine){self.engine=[AVAudioEngine new];self.voices=[NSMutableArray new];self.nextVoice=0;
  for(NSUInteger i=0;i<64;i++){AVAudioPlayerNode *voice=[AVAudioPlayerNode new];[self.engine attachNode:voice];[self.engine connect:voice to:self.engine.mainMixerNode format:format];[self.voices addObject:voice];}}
}

-(BOOL)command:(NSDictionary*)command {
 if(command[@"onboarding"]){
  self.active=[command[@"onboarding"]boolValue];NSString *path=[command[@"song"]isKindOfClass:NSString.class]?command[@"song"]:nil;
  [self.song stop];self.song=nil;
  if(self.active&&path){NSError *error=nil;self.song=[[AVAudioPlayer alloc]initWithContentsOfURL:[NSURL fileURLWithPath:path] error:&error];self.song.numberOfLoops=-1;self.song.volume=.55;if(![self.song play]){fprintf(stderr,"Onboarding song: %s\n",error.localizedDescription.UTF8String?:"output unavailable");return NO;}}
  if(!self.active){for(AVAudioPlayerNode *voice in self.voices)[voice stop];[self.engine stop];self.voices=nil;self.engine=nil;}
  return YES;
 }
 NSArray *samples=[command[@"pcm"]isKindOfClass:NSArray.class]?command[@"pcm"]:nil;
 if(!self.active||!samples.count||samples.count>192000||samples.count%2)return NO;
 AVAudioFormat *format=[[AVAudioFormat alloc]initStandardFormatWithSampleRate:48000 channels:2];
 [self prepareCueEngine];
 AVAudioPCMBuffer *pcm=[[AVAudioPCMBuffer alloc]initWithPCMFormat:format frameCapacity:(AVAudioFrameCount)(samples.count/2)];pcm.frameLength=pcm.frameCapacity;
 float gain=fmax(0.,fmin(1.,[command[@"gain"]floatValue]));
 for(NSUInteger i=0;i<pcm.frameLength;i++){pcm.floatChannelData[0][i]=[samples[2*i]floatValue]*gain;pcm.floatChannelData[1][i]=[samples[2*i+1]floatValue]*gain;}
 if(!self.engine.running&&![self.engine startAndReturnError:NULL])return NO;
 // Each trigger owns an independent node. Saturation steals the oldest voice,
 // never appends a cue behind another cue on a FIFO timeline.
 AVAudioPlayerNode *voice=self.voices[self.nextVoice++%self.voices.count];[voice stop];[voice scheduleBuffer:pcm completionHandler:nil];[voice play];return YES;
}
@end
static MirrorOnboardingAudio *onboardingPlayer(void) {
 static MirrorOnboardingAudio *audio;
 static dispatch_once_t once;
 dispatch_once(&once,^{audio=[MirrorOnboardingAudio new];});
 return audio;
}
// The renderer only observes the clock. Never queue behind cue playback.
double ww_onboarding_seconds(void) {
 AVAudioPlayer *song=onboardingPlayer().song;
 return song.isPlaying ? song.currentTime : -1.0;
}
static bool ww_onboarding_audio_command(NSDictionary *command){
 MirrorOnboardingAudio *audio=onboardingPlayer();
 @try{return [audio command:command];}@catch(NSException *e){fprintf(stderr,"Onboarding audio: %s\n",e.reason.UTF8String);return false;}}
