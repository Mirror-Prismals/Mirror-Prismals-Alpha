// Small ABI-safe boundary around libopus' variadic control function. No DSP runs
// on the native real-time callback: this is called by the optional relay worker.
#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <pthread.h>

typedef void *(*create_fn)(int,int,int,int*);
typedef void *(*decoder_create_fn)(int,int,int*);
typedef int (*ctl_fn)(void*,int,...);
typedef int (*encode_fn)(void*,const float*,int,unsigned char*,int);
typedef int (*decode_fn)(void*,const unsigned char*,int,float*,int,int);
typedef void (*destroy_fn)(void*);
static struct {void *library;create_fn enc;decoder_create_fn dec;ctl_fn ctl;encode_fn encode;decode_fn decode;destroy_fn enc_destroy,dec_destroy;int ready;} api;
static pthread_once_t once=PTHREAD_ONCE_INIT;
static void load_api(void){
 const char *override=getenv("WORMWOOD_OPUS_LIBRARY");
 if(override&&*override)api.library=dlopen(override,RTLD_NOW|RTLD_LOCAL);
 else {const char *paths[]={"@executable_path/../Frameworks/libopus.0.dylib","@executable_path/../../Frameworks/libopus.0.dylib","/opt/homebrew/lib/libopus.0.dylib","/usr/local/lib/libopus.0.dylib",NULL};for(int i=0;paths[i]&&!api.library;i++)api.library=dlopen(paths[i],RTLD_NOW|RTLD_LOCAL);}
 if(!api.library)return;
 api.enc=(create_fn)dlsym(api.library,"opus_encoder_create");api.dec=(decoder_create_fn)dlsym(api.library,"opus_decoder_create");api.ctl=(ctl_fn)dlsym(api.library,"opus_encoder_ctl");api.encode=(encode_fn)dlsym(api.library,"opus_encode_float");api.decode=(decode_fn)dlsym(api.library,"opus_decode_float");api.enc_destroy=(destroy_fn)dlsym(api.library,"opus_encoder_destroy");api.dec_destroy=(destroy_fn)dlsym(api.library,"opus_decoder_destroy");
 api.ready=api.enc&&api.dec&&api.ctl&&api.encode&&api.decode&&api.enc_destroy&&api.dec_destroy;
}
int mirror_opus_available(void){pthread_once(&once,load_api);return api.ready;}
int mirror_opus_encode(const float *audio,int frames,int bitrate,uint8_t *bytes,int capacity,int *lengths,int *count,int *skip){
 if(!mirror_opus_available()||!audio||!bytes||!lengths||!count||!skip||frames<1||frames>2048||capacity<4*4096||(bitrate!=128000&&bitrate!=256000))return -1;
 for(int i=0;i<frames*2;i++)if(!isfinite(audio[i])||fabsf(audio[i])>16)return -2;
 int err=0;void *encoder=api.enc(48000,2,2049,&err);if(!encoder||err<0)return -3;
 int ok=api.ctl(encoder,4002,bitrate);if(ok>=0)ok=api.ctl(encoder,4027,skip);
 if(ok<0||*skip<0||*skip>960){api.enc_destroy(encoder);return -4;}
 *count=(frames+*skip+959)/960;float block[960*2];
 for(int p=0;p<*count;p++){memset(block,0,sizeof(block));int offset=p*960,available=frames-offset;if(available>960)available=960;if(available>0)memcpy(block,audio+offset*2,(size_t)available*2*sizeof(float));int n=api.encode(encoder,block,960,bytes+p*4096,4096);if(n<=0||n>4096){api.enc_destroy(encoder);return -5;}lengths[p]=n;}
 api.enc_destroy(encoder);return 0;
}
int mirror_opus_decode(const uint8_t *bytes,const int *lengths,int count,int frames,int skip,float *audio,int capacity){
 if(!mirror_opus_available()||!bytes||!lengths||!audio||frames<1||frames>2048||skip<0||skip>960||count<1||count>4||count!=(frames+skip+959)/960||capacity<frames*2)return -1;
 int err=0;void *decoder=api.dec(48000,2,&err);if(!decoder||err<0)return -2;
 float decoded[4*960*2];
 for(int p=0;p<count;p++){if(lengths[p]<1||lengths[p]>4096){api.dec_destroy(decoder);return -3;}int n=api.decode(decoder,bytes+p*4096,lengths[p],decoded+p*960*2,960,0);if(n!=960){api.dec_destroy(decoder);return -4;}}
 api.dec_destroy(decoder);memcpy(audio,decoded+skip*2,(size_t)frames*2*sizeof(float));
 for(int i=0;i<frames*2;i++)if(!isfinite(audio[i])||fabsf(audio[i])>16)return -5;
 return 0;
}
