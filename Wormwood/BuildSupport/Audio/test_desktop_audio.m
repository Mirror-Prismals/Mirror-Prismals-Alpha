#import "../../Platform/DesktopAudio.m"
#include <assert.h>
int main(){@autoreleasepool{
 AudioStreamBasicDescription fmt={48000,kAudioFormatLinearPCM,kAudioFormatFlagIsFloat|kAudioFormatFlagIsPacked,8,1,8,2,32,0};
 CMAudioFormatDescriptionRef desc=NULL;assert(CMAudioFormatDescriptionCreate(NULL,&fmt,0,NULL,0,NULL,NULL,&desc)==0);
 float samples[]={.1f,-.2f,NAN,.4f,.5f,-.6f};CMBlockBufferRef block=NULL;
 assert(CMBlockBufferCreateWithMemoryBlock(NULL,NULL,sizeof(samples),NULL,NULL,0,sizeof(samples),0,&block)==0);
 assert(CMBlockBufferReplaceDataBytes(samples,block,0,sizeof(samples))==0);
 CMSampleBufferRef buffer=NULL;
 assert(CMAudioSampleBufferCreateReadyWithPacketDescriptions(NULL,block,desc,3,kCMTimeZero,NULL,&buffer)==0);
 atomic_store(&captureState,2);MirrorDesktopAudio *capture=[MirrorDesktopAudio new];
 [capture stream:(SCStream *)(id)capture didOutputSampleBuffer:buffer ofType:SCStreamOutputTypeAudio];
 float out[8];assert(mirror_desktop_audio_read(out,4)==1);assert(mirror_desktop_audio_read(out,3)==2);out[6]=out[7]=0;
 assert(out[0]==.1f&&out[1]==-.2f&&out[2]==0&&out[3]==.4f&&out[4]==.5f&&out[5]==-.6f&&out[6]==0&&out[7]==0);
 atomic_store(&captureState,-1);assert(mirror_desktop_audio_read(out,4)==-1);
 CFRelease(buffer);CFRelease(block);CFRelease(desc);
 fmt.mFormatFlags|=kAudioFormatFlagIsNonInterleaved;fmt.mBytesPerPacket=fmt.mBytesPerFrame=4;
 assert(CMAudioFormatDescriptionCreate(NULL,&fmt,0,NULL,0,NULL,NULL,&desc)==0);
 float planar[]={.1f,.2f,.3f,-.4f,-.5f,-.6f};
 assert(CMBlockBufferCreateWithMemoryBlock(NULL,NULL,sizeof(planar),NULL,NULL,0,sizeof(planar),0,&block)==0);
 assert(CMBlockBufferReplaceDataBytes(planar,block,0,sizeof(planar))==0);
 assert(CMAudioSampleBufferCreateReadyWithPacketDescriptions(NULL,block,desc,3,kCMTimeZero,NULL,&buffer)==0);
 atomic_store(&captureState,2);[capture stream:(SCStream *)(id)capture didOutputSampleBuffer:buffer ofType:SCStreamOutputTypeAudio];
 assert(mirror_desktop_audio_read(out,3)==2);assert(out[0]==.1f&&out[1]==-.4f&&out[4]==.3f&&out[5]==-.6f);
 atomic_store(&rd,0);atomic_store(&wr,CAP-1);[capture stream:(SCStream *)(id)capture didOutputSampleBuffer:buffer ofType:SCStreamOutputTypeAudio];assert(mirror_desktop_audio_read(out,3)==-2);
 atomic_fetch_add(&generation,1);atomic_store(&captureState,1);assert(mirror_desktop_audio_read(out,3)==1);assert(atomic_load(&rd)==atomic_load(&wr));
 CFRelease(buffer);CFRelease(block);CFRelease(desc);puts("PASS native interleaved/planar PCM, overflow reporting, nonfinite sanitation, partial-buffer preservation and failure status");
}}
