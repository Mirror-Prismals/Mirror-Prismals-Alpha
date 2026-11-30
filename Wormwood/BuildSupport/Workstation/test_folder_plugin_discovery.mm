// Run with engine root and a controlled USER root containing the browser CLAP
// fixture in USER_PLUGINS/Effects/nested and VST2 fixture bundle in Effects.
#import <Cocoa/Cocoa.h>
#include "Bridge.h"
#include "json.hpp"
#include <iostream>
#include <stdexcept>
int main(int argc, char** argv) { @autoreleasepool {
    if(argc!=3)return 2;
    [NSApplication sharedApplication];
    void* host=ww_plugins_create();
    using Json=nlohmann::json;
    auto command=[&](Json q){return Json::parse(ww_plugins_command(host,q.dump().c_str()));};
    auto before=command({{"op","add"},{"stock","LShaping"},{"track","a"},{"track_kind","audio"}});
    for(int repeat=0;repeat<2;++repeat){
        auto result=command({{"op","scan"},{"root",argv[1]},{"user_root",argv[2]},{"refresh",true}});
        if(result.contains("error"))throw std::runtime_error(result.dump());
        int clap=0,vst2=0;
        for(const auto& row:result["catalog"]){
            if(row.value("plugin_id","")=="mirror.test.browser-preview"){
                ++clap;
                if(row.value("folder","")!="Effects/nested")throw std::runtime_error("Lost CLAP folder label");
            }
            if(row.value("format","")=="VST2"){
                ++vst2;
                if(row.value("folder","")!="Effects")throw std::runtime_error("Lost VST2 folder label");
            }
        }
        if(clap!=1||vst2!=1)throw std::runtime_error("Missing, duplicated or staged plugins discovered");
        if(before["inserts"]!=result["inserts"])throw std::runtime_error("Scan changed active inserts");
    }
    ww_plugins_destroy(host);
    std::cout<<"Nested CLAP/VST2 discovery, folder labels, hidden staging and retained inserts passed.\n";
} }
