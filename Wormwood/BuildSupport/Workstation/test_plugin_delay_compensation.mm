// Offline native-host test. No editor, audio device, user project or preferences.
#import <Cocoa/Cocoa.h>
#include "Bridge.h"
#include "json.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <stdexcept>
#include <string>
#include <vector>
using Json=nlohmann::json;
void require(bool ok,const char* what){if(!ok)throw std::runtime_error(what);}
int main(int argc,char**argv){@autoreleasepool{try {
    require(argc==2,"Pass fixture USER root");
    void* host=ww_plugins_create();require(host,"Host creation");
    auto command=[&](Json q){auto r=Json::parse(ww_plugins_command(host,q.dump().c_str()));
        if(r.contains("error"))throw std::runtime_error(r.dump());return r;};
    auto status=command({{"op","scan"},{"root",argv[1]},{"user_root",argv[1]}});
    int delay=-1,gate=-1;
    for(auto&r:status["catalog"]){if(r["plugin_id"]=="audit.delay")delay=r["index"];if(r["plugin_id"]=="audit.gate")gate=r["index"];}
    require(delay>=0&&gate>=0,"Fixture discovery");
    auto add=[&](const char* track,int index){auto r=command({{"op","add"},{"index",index},{"track",track},{"track_kind","audio"},{"sample_rate",48000}});
        uint64_t id=0;for(auto&p:r["inserts"])if(p["track"]==track)id=p["id"];return id;};
    auto dynamic=add("dynamic",delay);add("dynamic",gate);
    add("gate",gate);
    auto bypass=add("delay_gate",delay);add("delay_gate",gate);
    add("gate_delay",gate);add("gate_delay",delay);
    add("two_delays_gate",delay);add("two_delays_gate",delay);add("two_delays_gate",gate);
    add("gate_two_delays",gate);add("gate_two_delays",delay);add("gate_two_delays",delay);
    require(ww_plugins_latency_frames(host,"gate","playback")==0,"Zero latency");
    require(ww_plugins_latency_frames(host,"delay_gate","playback")==4800,"One latency");
    require(ww_plugins_latency_frames(host,"two_delays_gate","playback")==9600,"Serial latency sum");
    auto render=[&](const char* track,uint64_t inputLatency=0){
        std::vector<float> result;std::array<float,128> notes{};
        for(int at=0;at<48000;at+=128){std::array<float,128> left,right;for(int i=0;i<128;++i)left[i]=right[i]=(uint64_t(at+i)<inputLatency?0.f:1.f);
            require(ww_plugins_process_chain_timeline_compensated(host,track,left.data(),right.data(),128,48000,at,120,at/24000.,4,4,notes.data(),"playback",at==0?1:0,inputLatency),"Render");
            result.insert(result.end(),left.begin(),left.end());}
        return result;};
    auto first=[](const std::vector<float>& a){auto p=std::find_if(a.begin(),a.end(),[](float f){return f>.5f;});return int(p-a.begin());};
    auto compare=[&](const std::vector<float>& a,const std::vector<float>& b,const char* what){size_t different=0;
        for(size_t i=0;i<a.size();++i)if(std::abs(a[i]-b[i])>.00001f)++different;
        // CLAP's fixed-point quarter representation may quantize a gate edge by one sample.
        if(different>8)throw std::runtime_error(std::string(what)+": "+std::to_string(different)+" mismatched frames");};
    auto one=render("delay_gate"),oneReference=render("gate_delay");
    auto two=render("two_delays_gate"),twoReference=render("gate_two_delays");
    compare(one,oneReference,"One-delay gate ordering");compare(two,twoReference,"Two-delay gate ordering");
    require(std::abs(first(one)-16800)<=1,"Gate follows 100ms delayed audio");
    require(std::abs(first(two)-21600)<=1,"Gate follows 200ms delayed audio");
    command({{"op","bypass"},{"id",bypass},{"value",true}});
    require(ww_plugins_latency_frames(host,"delay_gate","playback")==4800,"Bypass keeps latency");
    compare(render("delay_gate"),one,"Bypass phase stability");
    auto graph=render("gate",4800);require(std::abs(first(graph)-16800)<=1,"Graph input latency moves host clock");
    // Exact historical map can disagree with the caller's current tempo.
    // A 60 BPM historical position opens at 500 ms, not the 120 BPM 250 ms.
    std::vector<float> mapped;std::array<float,128> held{};
    for(int at=0;at<36000;at+=128){std::array<float,128> l,r;l.fill(1);r.fill(1);
        const double clocks[]={0.,double(at),60.,at/48000.,4.,4.};
        require(ww_plugins_process_chain_timeline_mapped(host,"gate",l.data(),r.data(),128,48000,at,120,at/24000.,4,4,held.data(),"playback",at==0?1:0,0,clocks,1),"Mapped tempo render");
        mapped.insert(mapped.end(),l.begin(),l.end());}
    require(std::abs(first(mapped)-24000)<=1,"Historical tempo map must override current tempo");
    std::array<float,128> l{},r{};const double missing[]={1.,0.,120.,0.,4.,4.};
    require(!ww_plugins_process_chain_timeline_mapped(host,"gate",l.data(),r.data(),128,48000,0,120,0,4,4,held.data(),"playback",1,0,missing,1),"Incomplete map must fail explicitly");
    command({{"op","remove"},{"id",bypass}});
    require(ww_plugins_latency_frames(host,"delay_gate","playback")==0,"Removing insert removes latency");
    require(std::abs(first(render("delay_gate"))-12000)<=1,"Remove restores undelayed clock");
    // A legitimate CLAP latency change is applied on reactivation, then picked
    // up by the next graph snapshot. DSP never allocates its compensation line.
    command({{"op","parameter"},{"id",dynamic},{"parameter",0},{"value",1.}});
    (void)render("dynamic");command({{"op","tick"}});
    require(ww_plugins_latency_frames(host,"dynamic","playback")==9600,"Latency-change notification refreshes compensation");
    require(std::abs(first(render("dynamic"))-21600)<=1,"Gate follows changed latency");
    ww_plugins_destroy(host);
    std::puts("PASS: native latency sums, 100/200ms tempo-gate phase, graph input clock, stable bypass, removal, exact historical tempo map and latency-change notification. No audio device or editor opened.");
    return 0;
}catch(const std::exception&e){std::fprintf(stderr,"FAIL: %s\n",e.what());return 1;}}}
