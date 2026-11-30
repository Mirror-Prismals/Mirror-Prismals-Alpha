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
bool ww_title_music_playlist(const char *json) {
    static MirrorTitleMusic *music;
    static dispatch_once_t once;
    dispatch_once(&once,^{ music=[MirrorTitleMusic new]; music.queue=dispatch_queue_create("org.salamander.title.audio",DISPATCH_QUEUE_SERIAL); });
    NSData *data=json?[[NSString stringWithUTF8String:json] dataUsingEncoding:NSUTF8StringEncoding]:nil;
    id value=data?[NSJSONSerialization JSONObjectWithData:data options:0 error:NULL]:nil;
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
