// Portable host adapter. Windows runs the exact same stock DSP as the
// AppKit host, in rack order, without spawning a VST worker for a stock insert.
#include <stdexcept>
#include <string>
#include "StockEqAutomation.h"
#include "StockSidechain.h"
#include "StockTuner.h"
#include "StockBalancePan.h"
#include "StockVuMeter.h"
using Json=nlohmann::json;
namespace eq=LShapingSystemLogic;
namespace {
struct Device {
    std::unique_ptr<LShapingTrackState> filter;
    StockEqAutomation::Controls authored;
    std::unique_ptr<StockBalancePan> pan;
    std::unique_ptr<StockTuner> tuner;
    std::unique_ptr<StockSidechain> side;
    std::unique_ptr<StockVuMeter> vu;
    std::string result;
    explicit Device(const std::string& id){
        if(id=="LShaping") filter=std::make_unique<LShapingTrackState>();
        else if(id=="BalancePan") pan=std::make_unique<StockBalancePan>();
        else if(id=="Tuner") tuner=std::make_unique<StockTuner>();
        else if(id=="Sidechain") side=std::make_unique<StockSidechain>();
        else if(id=="VuMeter") vu=std::make_unique<StockVuMeter>();
        else throw std::invalid_argument("Unknown stock device");
    }
    Json snapshot(double rate) const {
        Json row={{"latency_frames",0}};
        if(pan)row["state"]=pan->state();
        if(tuner){row["state"]=tuner->state();row["frequency_hz"]=tuner->frequency;row["confidence"]=tuner->confidence;}
        if(vu){row["state"]=vu->state();row["level_dbfs"]=vu->dbfs();vu->addReadings(row);}
        if(side){row["state"]=side->state();row["reduction_db"]=side->reduction;}
        if(filter){
            row["state"]=eq::Serialize(*filter);
            if(filter->linearPhase.load())row["latency_frames"]=StockEqDsp::LinearPath::latency;
            std::array<float,97> hz{},db{};
            for(unsigned i=0;i<hz.size();++i)hz[i]=20*std::pow(1000.f,float(i)/96.f);
            eq::ResponseCurveDb(*filter,hz.data(),db.data(),97,rate);
            row["response_db"]=db;
        }
        return row;
    }
    void control(const Json& q,double rate){
        if(q.contains("restore")){
            auto s=q.at("restore");
            // Host owns bypass. An insert skipped in the rack must resume
            // after unbypass even if its saved state had the switch on.
            s["bypassed"]=false;
            if(filter){eq::Deserialize(*filter,q.at("restore"));authored.capture(*filter);}
            if(pan)pan->restore(s);
            if(tuner)tuner->restore(s);
            if(vu)vu->restore(s);
            if(side)side->restore(s);
            return;
        }
        if(filter && q.value("op",std::string{})=="bypass"){
            authored.bypassed=q.at("value").get<bool>();
            filter->bypassed.store(authored.bypassed);
            return;
        }
        if(!q.contains("parameter"))return;
        // Never capture unrelated automation when a knob is turned.
        if(filter)authored.apply(*filter);
        const auto k=q.at("parameter").get<std::string>();
        const auto& v=q.at("value");
        if(pan)return pan->parameter(k,v);
        if(side)return side->parameter(k,v);
        if(vu&&k=="reset_meter"){vu->requestReset();return;}
        const double x=v.get<double>();
        if(!std::isfinite(x))throw std::invalid_argument("Invalid number");
        if(tuner&&k=="divisions")tuner->divisions=int(std::clamp(std::round(x),5.,96.));
        else if(tuner&&k=="reference_hz")tuner->reference=std::clamp(x,400.,480.);
        else if(filter&&k=="linear_phase"){
            if(x==1)eq::PrepareLinear(*filter);
            filter->linearPhase.store(x==1);eq::ResetPath(*filter,eq::ProcessingPath::Realtime);
        }else if(filter&&k=="gain_db")filter->gainDb.store(std::clamp(x,-24.,24.));
        else if(filter&&(k=="low_slope"||k=="high_slope")&&(x==6||x==12||x==18||x==24||x==30||x==36||x==48))
            filter->bands[k=="high_slope"].slopeDbOct.store(int(x));
        else if(filter&&(k=="low_hz"||k=="high_hz")){
            const double upper=std::min(20000.,rate*.475);
            const bool hi=k=="high_hz";
            const double lo=hi?std::min(filter->bands[0].frequencyHz.load()*1.01,upper):20.;
            const double top=hi?upper:std::min(filter->bands[1].frequencyHz.load()/1.01,upper/1.01);
            filter->bands[hi].frequencyHz.store(std::clamp(x,lo,std::max(lo,top)));
        }else throw std::invalid_argument("Unknown stock parameter");
        if(filter)authored.capture(*filter);
    }
    void run(float* pcm,size_t frames,double rate,bool reset){
        if(reset){
            if(filter)eq::ResetPath(*filter,eq::ProcessingPath::Realtime);
            if(vu)vu->reset();
            if(tuner)tuner->reset();
            if(pan)pan->reset();
            if(side)side->reset();
        }
        constexpr int size=512;
        float l[size],r[size],a[size],b[size];
        while(frames){
            const int n=int(std::min<size_t>(frames,size));
            for(int i=0;i<n;++i){l[i]=pcm[2*i];r[i]=pcm[2*i+1];}
            if(filter)eq::ProcessStereo(*filter,l,r,n,rate,eq::ProcessingPath::Realtime);
            if(tuner)tuner->process(l,r,n,rate);
            if(pan)pan->process(l,r,a,b,n,rate);
            if(vu)vu->process(l,r,a,b,n,rate);
            if(side)side->process(l,r,a,b,n,rate);
            if(!tuner)for(int i=0;i<n;++i){pcm[i*2]=filter?l[i]:a[i];pcm[i*2+1]=filter?r[i]:b[i];}
            pcm+=2*n;frames-=n;
        }
    }
};
}
extern "C" void* ww_portable_new(const char* id) noexcept {
    try{return new Device(id);}catch(...){return nullptr;}
}
extern "C" void ww_portable_drop(Device* d) noexcept {delete d;}
extern "C" const char* ww_portable_command(Device* d,const char* cmd,double rate) noexcept {
    try{
        const auto q=Json::parse(cmd);
        const auto op=q.value("op",std::string{});
        if(op=="automation_catalog")d->result=(d->filter?StockEqAutomation::parameters():Json::array()).dump();
        else if(d->filter && op=="read_automation")d->result=Json(d->authored.normalized(q.at("parameter").get<uint32_t>(),rate)).dump();
        else if(d->filter && op=="save")d->result=Json{{"state",d->authored.serialize()}}.dump();
        else {d->control(q,rate);d->result=d->snapshot(rate).dump();}
        return d->result.c_str();
    }
    catch(...){return nullptr;}
}
extern "C" bool ww_portable_stage(Device* d,const float* pcm,int n) noexcept {
    try{if(!d->side)return false;d->side->stage(pcm,n);return true;}catch(...){return false;}
}
extern "C" bool ww_portable_process(Device* d,float* pcm,size_t n,double rate,bool reset) noexcept {
    try{d->run(pcm,n,rate,reset);return true;}catch(...){return false;}
}
// Called on the render-ahead owner. Keep the control-thread JSON route
// entirely out of the automation path.
extern "C" bool ww_portable_automate(Device* d,uint32_t id,double value,double rate) noexcept {
    return d->filter && StockEqAutomation::automate(*d->filter,id,value,rate);
}
extern "C" void ww_portable_reset_automation(Device* d) noexcept {
    if(d->filter)d->authored.apply(*d->filter);
}
