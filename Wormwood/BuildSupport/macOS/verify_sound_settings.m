// Isolated native controls/persistence and layout check. Compile with Cocoa.
#import <Cocoa/Cocoa.h>
#import "../../Render/PauseMenu.m"
static void require(BOOL condition,NSString *message) {if(!condition){NSLog(@"FAIL: %@",message);exit(1);}}
int main(int argc,const char **argv) {@autoreleasepool {
    require(NSProcessInfo.processInfo.environment[@"WORMWOOD_SETTINGS_DIRECTORY"].isAbsolutePath,@"isolated preferences required");
    [NSApplication sharedApplication];
    if(argc>1 && strcmp(argv[1],"--reload")==0) {
        require(fabs(ww_environment_sound_gain(2))<1e-6,@"wind mute survives process restart");
        require(fabs(ww_environment_sound_gain(12)-0.125)<1e-6,@"master and bird levels survive process restart");
        require(fabs(ww_environment_sound_gain(8)-0.35)<1e-6,@"water level survives process restart");
        puts("Sound preference reload passed.");return 0;
    }
    require(ww_pause_service(37,0),@"echo toggle service");require(ww_audio_reflection_gain()==0.f,@"echoes off");
    require(ww_pause_service(37,0),@"echo toggle service");require(ww_audio_reflection_gain()==1.f,@"echoes on");
    require(ww_pause_service(38,0),@"reset sound service");
    NSArray *values=@[@0.5,@0.,@0.25,@1.,@0.7,@1.,@1.];
    for(NSUInteger i=0;i<7;i++)require(ww_pause_service(30+(uint32_t)i,[values[i]doubleValue]),@"sound service");
    require(ww_environment_sound_gain(2)==0.,@"wind mute");
    for(uint32_t ch=12;ch<=15;ch++)require(fabs(ww_environment_sound_gain(ch)-0.125)<1e-6,@"all four birds share one level");
    require(fabs(ww_environment_sound_gain(8)-0.35)<1e-6,@"water and master multiply");
    require(ww_environment_sound_gain(17)==1.,@"workstation feedback stays independent");
    require(ww_environment_sound_gain(9)==0.5 && ww_environment_sound_gain(11)==0.5,@"ocean and depths master");
    require(!ww_pause_service(999,0),@"unknown OS operation rejected");
    puts("Native sound service, group gains and reset passed.");
}return 0;}
