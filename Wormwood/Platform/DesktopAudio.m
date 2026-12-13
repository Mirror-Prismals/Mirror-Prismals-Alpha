// Native capture service. ScreenCaptureKit delivers PCM on its own serial queue.
// No file, allocation, lock, or Rust call is performed by the PCM copy loop.
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreMedia/CoreMedia.h>
#import <stdatomic.h>
#import <unistd.h>
#define CAP 262144
static float pcm[CAP][2];
static _Atomic unsigned wr,rd;
static _Atomic int captureState; // 0 off, 1 permission/start pending, 2 running, -1 failed
static _Atomic unsigned generation;
static dispatch_queue_t pcmQueue;
static unsigned consumerGeneration;
@interface MirrorDesktopAudio : NSObject<SCStreamOutput,SCStreamDelegate>
@property SCStream *stream;
@property unsigned token;
@property NSTimer *refresh;
@end
// Include the OS-listed desktop applications, never the JACK output broker.
// A windowless broker absent from this catalog is excluded by the whitelist too.
static SCContentFilter *desktopFilter(SCShareableContent *content) {
 NSMutableArray<SCRunningApplication *> *apps=[NSMutableArray new];
 for(SCRunningApplication *app in content.applications){
  NSString *name=app.applicationName.lowercaseString;
  NSString *bundle=app.bundleIdentifier.lowercaseString;
  if(app.processID==getpid() || [name hasPrefix:@"jack"] || [bundle containsString:@"jackaudio"] || [name hasPrefix:@"mirror"] || [bundle hasPrefix:@"com.mirror"])continue;
  [apps addObject:app];
 }
 return [[SCContentFilter alloc] initWithDisplay:content.displays.firstObject includingApplications:apps exceptingWindows:@[]];
}
@implementation MirrorDesktopAudio
- (void)refreshApplications {
 unsigned token=self.token;__weak MirrorDesktopAudio *weak=self;
 [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:NO completionHandler:^(SCShareableContent *content,NSError *error){
  dispatch_async(dispatch_get_main_queue(),^{MirrorDesktopAudio *capture=weak;if(!capture||token!=atomic_load(&generation)||error||!content.displays.count)return;
   [capture.stream updateContentFilter:desktopFilter(content) completionHandler:^(NSError *e){if(e&&token==atomic_load(&generation))atomic_store(&captureState,-1);}];
  });
 }];
}
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error { if(self.token==atomic_load(&generation))atomic_store(&captureState,-1); }
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
 if(self.token!=atomic_load(&generation))return;
 if(type!=SCStreamOutputTypeAudio || !CMSampleBufferDataIsReady(sample)) return;
 const AudioStreamBasicDescription *fmt=CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(sample));
 if(!fmt || !(fmt->mFormatFlags&kAudioFormatFlagIsFloat) || fmt->mBitsPerChannel!=32) return;
 CMBlockBufferRef block=NULL;
 // Two planar buffers require space beyond AudioBufferList's first buffer.
 struct { AudioBufferList list; AudioBuffer extra; } storage={0};
 size_t needed=0;
 OSStatus status=CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample,&needed,NULL,0,NULL,NULL,0,NULL);
 if(status!=noErr || needed>sizeof(storage))return;
 status=CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample,NULL,&storage.list,needed,NULL,NULL,0,&block);
 if(status!=noErr) return;
 unsigned write=atomic_load_explicit(&wr,memory_order_relaxed),read=atomic_load_explicit(&rd,memory_order_acquire);
 size_t frames=CMSampleBufferGetNumSamples(sample);
 for(size_t i=0;i<frames;i++) {
  unsigned next=(write+1)%CAP;if(next==read){atomic_store(&captureState,-2);break;}
  for(unsigned ch=0;ch<2;ch++) {
   unsigned b=storage.list.mNumberBuffers>1?ch:0;
   AudioBuffer buf=storage.list.mBuffers[b];unsigned stride=buf.mNumberChannels;
   size_t at=i*stride+(storage.list.mNumberBuffers>1?0:ch);
   float v=(at*sizeof(float)<buf.mDataByteSize)?((float*)buf.mData)[at]:0;
   pcm[write][ch]=isfinite(v)?v:0;
  }
  write=next;
 }
 if(self.token==atomic_load(&generation))atomic_store_explicit(&wr,write,memory_order_release);
 if(block)CFRelease(block);
}
@end
static MirrorDesktopAudio *owner;
void mirror_desktop_audio_enable(unsigned rate,int enabled) {
 dispatch_async(dispatch_get_main_queue(),^{
  if(!enabled){
   atomic_fetch_add(&generation,1);MirrorDesktopAudio *old=owner;owner=nil;[old.refresh invalidate];old.refresh=nil;
   [old.stream stopCaptureWithCompletionHandler:^(NSError *e){NSError *ignored=nil;[old.stream removeStreamOutput:old type:SCStreamOutputTypeAudio error:&ignored];old.stream=nil;}];
   atomic_store(&captureState,0);return;
  }
  if(atomic_load(&captureState)!=0)return;
  atomic_store(&captureState,1);unsigned token=atomic_fetch_add(&generation,1)+1;
  if(!pcmQueue)pcmQueue=dispatch_queue_create("mirror.desktop.pcm",DISPATCH_QUEUE_SERIAL);
  [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:NO completionHandler:^(SCShareableContent *content,NSError *error){
   dispatch_async(dispatch_get_main_queue(),^{
    if(token!=atomic_load(&generation))return;
    if(error||!content.displays.count){atomic_store(&captureState,-1);return;}
    owner=[MirrorDesktopAudio new];owner.token=token;
    SCContentFilter *filter=desktopFilter(content);
    SCStreamConfiguration *config=[SCStreamConfiguration new];config.width=2;config.height=2;config.minimumFrameInterval=CMTimeMake(1,1);config.capturesAudio=YES;config.excludesCurrentProcessAudio=YES;config.sampleRate=rate;config.channelCount=2;
    owner.stream=[[SCStream alloc] initWithFilter:filter configuration:config delegate:owner];
    NSError *e=nil;[owner.stream addStreamOutput:owner type:SCStreamOutputTypeAudio sampleHandlerQueue:pcmQueue error:&e];
    if(e){atomic_store(&captureState,-1);return;}
    __weak MirrorDesktopAudio *weak=owner;owner.refresh=[NSTimer scheduledTimerWithTimeInterval:2. repeats:YES block:^(NSTimer *timer){[weak refreshApplications];}];
    [owner.stream startCaptureWithCompletionHandler:^(NSError *e){if(token==atomic_load(&generation))atomic_store(&captureState,e?-1:2);}];
   });
  }];
 });
}
int mirror_desktop_audio_read(float *output,unsigned frames) {
 unsigned current=atomic_load(&generation);if(consumerGeneration!=current){consumerGeneration=current;atomic_store_explicit(&rd,atomic_load_explicit(&wr,memory_order_acquire),memory_order_release);return 1;}
 if(atomic_load(&captureState)!=2)return atomic_load(&captureState);
 unsigned read=atomic_load_explicit(&rd,memory_order_relaxed),write=atomic_load_explicit(&wr,memory_order_acquire);
 // Preserve complete blocks. Never silently drop samples or invent a full block.
 unsigned available=(write+CAP-read)%CAP;
 if(available<frames)return 1;
 for(unsigned i=0;i<frames;i++){if(read==write){output[2*i]=output[2*i+1]=0;continue;}output[2*i]=pcm[read][0];output[2*i+1]=pcm[read][1];read=(read+1)%CAP;}
 atomic_store_explicit(&rd,read,memory_order_release);return 2;
}
