// Additional production-DSP checks, independent of the UI and audio device.
// clang++ -O2 -std=c++17 -IAudio/Plugins/vendor \
//   BuildSupport/Workstation/test_stock_eq_quality.cpp \
//   Audio/Plugins/native/StockEq.cpp -o /tmp/test_stock_eq_quality
// Native-host mode: add -DSTOCK_EQ_NATIVE_HOST, omit StockEq.cpp, and link the
// freshly built libwormwood_plugins.a plus Cocoa/AudioToolbox/AudioUnit/
// CoreFoundation frameworks. It drives the real public bridge, no audio device.
#include "../../Audio/Plugins/native/StockEq.h"
#ifdef STOCK_EQ_NATIVE_HOST
#include "../../Audio/Plugins/native/Bridge.h"
#endif
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdlib>
#include <iostream>
#include <limits>
#include <new>
#include <stdexcept>
#include <vector>

namespace {
bool countAllocations=false;
std::size_t allocations=0;
}
void* operator new(std::size_t size) {
    if(countAllocations)++allocations;
    if(void* p=std::malloc(size?size:1))return p;
    throw std::bad_alloc();
}
void* operator new[](std::size_t size) {return ::operator new(size);}
void operator delete(void* p) noexcept {std::free(p);}
void operator delete[](void* p) noexcept {std::free(p);}
void operator delete(void* p,std::size_t) noexcept {std::free(p);}
void operator delete[](void* p,std::size_t) noexcept {std::free(p);}
#if defined(__cpp_aligned_new)
void* operator new(std::size_t size,std::align_val_t alignment) {
    if(countAllocations)++allocations;
    void* p=nullptr;
    if(posix_memalign(&p,std::size_t(alignment),size?size:1)==0)return p;
    throw std::bad_alloc();
}
void* operator new[](std::size_t size,std::align_val_t alignment) {return ::operator new(size,alignment);}
void operator delete(void* p,std::align_val_t) noexcept {std::free(p);}
void operator delete[](void* p,std::align_val_t) noexcept {std::free(p);}
void operator delete(void* p,std::size_t,std::align_val_t) noexcept {std::free(p);}
void operator delete[](void* p,std::size_t,std::align_val_t) noexcept {std::free(p);}
#endif

namespace {
using namespace LShapingSystemLogic;
constexpr double pi=3.14159265358979323846;
constexpr int block=127,events=36;
using Samples=std::array<float,block+2>;
void require(bool ok,const char* message) {if(!ok)throw std::runtime_error(message);}
void set(LShapingTrackState& s,int event,float rate) {
    const float upper=std::min(20000.f,rate*.475f);
    constexpr int slopes[]={6,12,18,24,30,36,48};
    const float low=event%3==0?20.f:event%3==1?180.f:upper*.64f;
    s.bands[0].frequencyHz=low;
    s.bands[1].frequencyHz=event%4==0?low*1.01f:upper;
    s.bands[0].slopeDbOct=slopes[event%7];
    s.bands[1].slopeDbOct=slopes[(event*3+1)%7];
    s.gainDb=float((event%5-2)*12);
    s.bypassed=event%9==7;
}
void fill(Samples& x,int event,float rate,double phase=0,double scale=1) {
    x.front()=12345.125f;x.back()=-54321.25f;
    for(int i=0;i<block;++i){const double t=(event*block+i)/double(rate);
        x[i+1]=float(scale*(.12*std::sin(2*pi*31*t+phase)
            +.04*std::sin(2*pi*997*t+phase)+.015*std::sin(2*pi*std::min(18000.,rate*.43)*t+phase)));
    }
}
void check(const Samples& x) {
    require(x.front()==12345.125f&&x.back()==-54321.25f,"buffer guard overwritten");
    for(int i=1;i<=block;++i)require(std::isfinite(x[i]),"nonfinite PCM");
}
void healthy(const LShapingTrackState& s) {
    require(s.realtime.invalidCoefficientSets==0&&s.offline.invalidCoefficientSets==0,"coefficient failure");
    require(s.realtime.invalidSamples==0&&s.offline.invalidSamples==0,"sample recovery");
}
void stereo(LShapingTrackState& s,Samples& l,Samples& r,float rate,ProcessingPath path) {
    ProcessStereo(s,l.data()+1,r.data()+1,block,rate,path);check(l);check(r);
}
#ifdef STOCK_EQ_NATIVE_HOST
std::size_t nativeHost() {
    using Json=nlohmann::json;
    struct Owner {
        void* value=ww_plugins_create();
        ~Owner(){if(value)ww_plugins_destroy(value);}
    } host;
    require(host.value,"native host creation failed");
    const auto command=[&](const Json& q){
        const std::string encoded=q.dump();
        const char* answer=ww_plugins_command(host.value,encoded.c_str());
        require(answer,"native host gave no reply");
        const Json result=Json::parse(answer);
        require(!result.contains("error"),"native host command failed");
        return result;
    };
    const auto added=command({{"op","add"},{"track","quality"},{"track_kind","audio"},{"stock","LShaping"},{"sample_rate",44100}});
    const auto id=added.at("inserts").at(0).at("id").get<uint64_t>();
    command({{"op","stock_parameter"},{"id",id},{"parameter","gain_db"},{"value",3.}});
    command({{"op","stock_parameter"},{"id",id},{"parameter","high_hz"},{"value",16000.}});
    command({{"op","stock_parameter"},{"id",id},{"parameter","low_slope"},{"value",24}});
    const auto authored=command({{"op","save"},{"id",id}}).at("state");
    const auto manual=Json::parse(authored.get<std::vector<uint8_t>>());
    const auto settings=[](LShapingTrackState& direct,const Json& status){
        direct.gainDb=status.at("gain_db").get<float>();
        direct.bypassed=status.at("bypassed").get<bool>();
        for(int e=0;e<2;++e){
            direct.bands[e].frequencyHz=status.at("edges").at(e).at("frequency_hz").get<float>();
            direct.bands[e].slopeDbOct=status.at("edges").at(e).at("slope_db_oct").get<int>();
        }
    };
    std::array<float,128> held{};
    std::size_t frames=0;
    for(float rate:{44100.f,48000.f,192000.f}) {
        command({{"op","prepare_rate"},{"sample_rate",rate}});
        LShapingTrackState direct;
        for(int event=0;event<events;++event) {
            const std::array<double,6> normalized{{double(event%5)/4.,double(event%3)/5.,.7+double(event%3)/10.,
                double(event%7)/7.,double((event*3+1)%7)/7.,event%9==7?1.:0.}};
            for(uint32_t parameter=0;parameter<normalized.size();++parameter)
                require(ww_plugins_automate(host.value,id,parameter,normalized[parameter]),"native automation rejected");
            const auto status=command({{"op","status"}}).at("inserts").at(0).at("state");
            require(command({{"op","save"},{"id",id}}).at("state")==authored,"CC changed saved manual settings");
            settings(direct,status);
            Samples l{},r{};fill(l,event,rate);fill(r,event,rate,.713);
            auto expectedL=l,expectedR=r;
            const int discontinuity=event==0||event==events/2;
            if(discontinuity)ResetPath(direct,ProcessingPath::Realtime);
            require(ww_plugins_process_timeline(host.value,"quality",l.data()+1,r.data()+1,block,rate,
                event*block,120.,double(event*block)/rate*2,4,4,held.data(),discontinuity),"native PCM processing failed");
            stereo(direct,expectedL,expectedR,rate,ProcessingPath::Realtime);
            require(l==expectedL&&r==expectedR,"native bridge PCM differs from direct DSP");
            healthy(direct);frames+=block;
        }
        require(ww_plugins_reset_stock_automation(host.value,"quality"),"cannot restore authored target");
        const auto restored=command({{"op","status"}}).at("inserts").at(0).at("state");
        require(restored==manual,"automation reset did not restore authored target");
        settings(direct,restored);
        Samples l{},r{};fill(l,events,rate);fill(r,events,rate,.713);
        auto expectedL=l,expectedR=r;
        require(ww_plugins_process_timeline(host.value,"quality",l.data()+1,r.data()+1,block,rate,
            events*block,120.,double(events*block)/rate*2,4,4,held.data(),0),"restored native PCM processing failed");
        stereo(direct,expectedL,expectedR,rate,ProcessingPath::Realtime);
        require(l==expectedL&&r==expectedR,"automation reset cleared filter history");
        healthy(direct);frames+=block;
    }
    {
        Samples l{},r{};fill(l,events+1,192000);fill(r,events+1,192000,.713);
        l[11]=std::numeric_limits<float>::quiet_NaN();
        require(!ww_plugins_process_timeline(host.value,"quality",l.data()+1,r.data()+1,block,192000,
            (events+1)*block,120.,0.,4,4,held.data(),0),"native host accepted repaired audio as success");
        auto health=command({{"op","status"}}).at("inserts").at(0).at("dsp_health");
        require(health.at("invalid_samples").get<uint64_t>()==1,"native sample recovery was not exposed");
        fill(l,events+2,192000);fill(r,events+2,192000,.713);
        require(ww_plugins_process_timeline(host.value,"quality",l.data()+1,r.data()+1,block,192000,
            (events+2)*block,120.,0.,4,4,held.data(),1),"native host could not restart after a rejected block");
        health=command({{"op","status"}}).at("inserts").at(0).at("dsp_health");
        require(health.at("invalid_samples").get<uint64_t>()==0&&health.at("invalid_coefficient_sets").get<uint64_t>()==0,
            "healthy native restart retained a fault");
        check(l);check(r);
    }
    command({{"op","remove"},{"id",id}});
    Samples l{},r{};fill(l,0,192000);fill(r,0,192000,.713);const auto beforeL=l,beforeR=r;
    require(ww_plugins_process_timeline(host.value,"quality",l.data()+1,r.data()+1,block,192000,
        0,120.,0.,4,4,held.data(),1),"empty native chain processing failed");
    require(l==beforeL&&r==beforeR,"removed insert still changes PCM");
    return frames;
}
#endif
}

int main() try {
    using namespace LShapingSystemLogic;
    double monoDifference=0,levelDifference=0;
    std::size_t frames=0;
    bool headroomUsed=false;
    for(float rate:{8000.f,44100.f,48000.f,96000.f,192000.f,384000.f}) {
        LShapingTrackState together,monoL,monoR,identical,isolated,paths,reference,scaled;
        for(int event=0;event<events;++event) {
            for(auto* s:{&together,&monoL,&monoR,&identical,&isolated,&paths,&reference,&scaled})set(*s,event,rate);
            Samples l{},r{};fill(l,event,rate);fill(r,event,rate,.713);
            auto ml=l,mr=r;
            auto il=l,ir=l,zl=l,zr=l;
            for(int i=1;i<=block;++i)zr[i]=0;
            auto rl=l,rr=r,ol=l,or_=r,sl=l,sr=r;
            // Powers of two isolate nonlinear processing/hidden limiting from
            // trivial float scaling error. Peaks >1 are intentional headroom.
            for(int i=1;i<=block;++i){sl[i]*=16;sr[i]*=16;}
            countAllocations=true;
            stereo(together,l,r,rate,ProcessingPath::Realtime);
            ProcessMono(monoL,ml.data()+1,block,rate,ProcessingPath::Realtime);
            ProcessMono(monoR,mr.data()+1,block,rate,ProcessingPath::Realtime);
            check(ml);check(mr);
            stereo(identical,il,ir,rate,ProcessingPath::Realtime);
            stereo(isolated,zl,zr,rate,ProcessingPath::Realtime);
            stereo(paths,rl,rr,rate,ProcessingPath::Realtime);
            stereo(paths,ol,or_,rate,ProcessingPath::Offline);
            stereo(scaled,sl,sr,rate,ProcessingPath::Realtime);
            auto refL=ml,refR=mr;
            fill(refL,event,rate);fill(refR,event,rate,.713);
            stereo(reference,refL,refR,rate,ProcessingPath::Offline);
            if(event==events/2)ResetPath(paths,ProcessingPath::Realtime);
            countAllocations=false;
            for(int i=1;i<=block;++i){
                monoDifference=std::max({monoDifference,std::abs(double(l[i])-ml[i]),std::abs(double(r[i])-mr[i])});
                require(il[i]==ir[i],"equal stereo input diverged");
                require(zr[i]==0,"crosstalk into silent channel");
                require(ol[i]==refL[i]&&or_[i]==refR[i],"realtime reset altered offline history");
                if(event<=events/2)require(rl[i]==ol[i]&&rr[i]==or_[i],"realtime/offline mismatch");
                levelDifference=std::max({levelDifference,std::abs(double(sl[i])/16-l[i]),std::abs(double(sr[i])/16-r[i])});
                headroomUsed|=std::abs(sl[i])>1||std::abs(sr[i])>1;
            }
            for(auto* s:{&together,&monoL,&monoR,&identical,&isolated,&paths,&reference,&scaled})healthy(*s);
            frames+=block;
        }
        // A fresh silent instance must stay exactly silent during automation.
        LShapingTrackState silent;
        for(int event=0;event<events;++event){set(silent,event,rate);Samples l{},r{};fill(l,event,rate);fill(r,event,rate);
            for(int i=1;i<=block;++i)l[i]=r[i]=0;
            stereo(silent,l,r,rate,ProcessingPath::Realtime);
            for(int i=1;i<=block;++i)require(l[i]==0&&r[i]==0,"automation generated signal from silence");
        }
        healthy(silent);
        // A malformed left input must not contaminate the right channel or
        // reset its running histories. Exercise the recovery inside a tail.
        LShapingTrackState fault,control;
        for(int event=0;event<8;++event){set(fault,event,rate);set(control,event,rate);
            Samples l{},r{};fill(l,event,rate);fill(r,event,rate,.713);
            auto cl=l,cr=r;
            if(event==4)l[17]=std::numeric_limits<float>::quiet_NaN();
            stereo(fault,l,r,rate,ProcessingPath::Realtime);
            stereo(control,cl,cr,rate,ProcessingPath::Realtime);
            require(r==cr,"left input recovery contaminated right channel");
        }
        require(fault.realtime.invalidSamples==1,"malformed input was not counted exactly once");
        require(fault.realtime.invalidCoefficientSets==0,"fault fixture coefficient failure");
        healthy(control);
    }
    require(allocations==0,"DSP processing allocated memory");
    require(headroomUsed,"headroom fixture never exceeded full scale");
    require(monoDifference<2e-6,"mono/stereo processing mismatch");
    require(levelDifference<2e-6,"level scaling exposed nonlinear processing or limiting");
    std::cout<<"PASS quality_frames="<<frames<<" allocations="<<allocations
        <<" mono_stereo_error="<<monoDifference<<" level_scaling_error="<<levelDifference
        <<" stereo_identity=exact crosstalk=zero silence=exact offline_reset=independent\n";
#ifdef STOCK_EQ_NATIVE_HOST
    std::cout<<"PASS native_host_frames="<<nativeHost()<<" automated_pcm=exact discontinuity_reset=exact removal=exact authored_save=unchanged authored_restore=exact invalid_audio=rejected retry=healthy\n";
#endif
    return 0;
} catch(const std::exception& e) {
    countAllocations=false;
    std::cerr<<"FAIL "<<e.what()<<"\n";return 1;
}
