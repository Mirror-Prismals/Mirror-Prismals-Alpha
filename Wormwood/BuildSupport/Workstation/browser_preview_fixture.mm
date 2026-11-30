// A controlled CLAP editor used only by test_browser_preview.mm.
#import <Cocoa/Cocoa.h>
#include <clap/clap.h>
#include <cstring>
@interface BrowserPreviewFixtureView:NSView
@end
@implementation BrowserPreviewFixtureView
-(void)drawRect:(NSRect)rect {
    [[NSColor colorWithSRGBRed:.08 green:.1 blue:.14 alpha:1.]setFill];NSRectFill(self.bounds);
    [[NSColor colorWithSRGBRed:.9 green:.25 blue:.45 alpha:1.]setFill];
    for(int i=0;i<5;i++)[[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(25+i*90,60,50,50)]fill];
}
@end
namespace {
struct Instance{clap_plugin_t plugin{};BrowserPreviewFixtureView* view=nil;};
Instance& instance(const clap_plugin_t* p){return *static_cast<Instance*>(p->plugin_data);}
const char* features[]={CLAP_PLUGIN_FEATURE_AUDIO_EFFECT,nullptr};
const clap_plugin_descriptor_t descriptor={CLAP_VERSION,"mirror.test.browser-preview","Browser Preview Fixture","Mirror tests","","","","1","Controlled editor",features};
const clap_plugin_gui_t gui=[] {
    clap_plugin_gui_t g{};
    g.is_api_supported=[](const clap_plugin_t*,const char* api,bool floating){return !floating&&!std::strcmp(api,CLAP_WINDOW_API_COCOA);};
    g.create=[](const clap_plugin_t* p,const char*,bool){instance(p).view=[[BrowserPreviewFixtureView alloc]initWithFrame:NSMakeRect(0,0,500,200)];return true;};
    g.destroy=[](const clap_plugin_t* p){[instance(p).view removeFromSuperview];instance(p).view=nil;};
    g.get_size=[](const clap_plugin_t*,uint32_t*w,uint32_t*h){*w=500;*h=200;return true;};
    g.set_parent=[](const clap_plugin_t*p,const clap_window_t*w){[(__bridge NSView*)w->cocoa addSubview:instance(p).view];return true;};
    g.show=[](const clap_plugin_t*){return true;};g.hide=g.show;
    return g;
}();
const clap_plugin_audio_ports_t ports={
    [](const clap_plugin_t*,bool)->uint32_t{return 1;},
    [](const clap_plugin_t*,uint32_t index,bool,clap_audio_port_info_t*info){if(index)return false;*info={};info->id=0;info->channel_count=2;info->flags=CLAP_AUDIO_PORT_IS_MAIN;info->port_type=CLAP_PORT_STEREO;info->in_place_pair=0;return true;}
};
const clap_plugin_factory_t factory={
    [](const clap_plugin_factory_t*)->uint32_t{return 1;},
    [](const clap_plugin_factory_t*,uint32_t i)->const clap_plugin_descriptor_t*{return i?nullptr:&descriptor;},
    [](const clap_plugin_factory_t*,const clap_host_t*,const char* id)->const clap_plugin_t*{
        if(std::strcmp(id,descriptor.id))return nullptr;
        auto* i=new Instance;auto& p=i->plugin;p.desc=&descriptor;p.plugin_data=i;
        p.init=[](const clap_plugin_t*){return true;};p.destroy=[](const clap_plugin_t*p){delete &instance(p);};
        p.activate=[](const clap_plugin_t*,double,uint32_t,uint32_t){return true;};p.deactivate=[](const clap_plugin_t*){};
        p.start_processing=[](const clap_plugin_t*){return true;};p.stop_processing=p.deactivate;p.reset=p.deactivate;
        p.process=[](const clap_plugin_t*,const clap_process_t*)->clap_process_status{return CLAP_PROCESS_SLEEP;};
        p.get_extension=[](const clap_plugin_t*,const char*id)->const void*{if(!std::strcmp(id,CLAP_EXT_GUI))return &gui;if(!std::strcmp(id,CLAP_EXT_AUDIO_PORTS))return &ports;return nullptr;};
        p.on_main_thread=p.deactivate;return &p;
    }
};
}
extern "C" CLAP_EXPORT const clap_plugin_entry_t clap_entry={CLAP_VERSION,[](const char*){return true;},[](){},[](const char*id)->const void*{return !std::strcmp(id,CLAP_PLUGIN_FACTORY_ID)?&factory:nullptr;}};
