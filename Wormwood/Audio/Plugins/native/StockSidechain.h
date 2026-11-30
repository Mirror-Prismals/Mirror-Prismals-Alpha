#pragma once
#include <algorithm>
#include <atomic>
#include <stdexcept>
#include <array>
#include <cmath>
#include <string>
#include <vector>
#include "json.hpp"

// Owned and processed by the serialized preparation thread. Detector storage
// is staged before rendering the target, never allocated by process().
struct StockSidechain {
    std::atomic<bool> bypassed{false};
    std::string source, mode="ducker";
    double threshold=-24., amount=6., ratio=4., attack=10., release=180., frequency=1000., q=1.;
    double envelope=0., reduction=0., g=0., k=1., eqMix=0.;
    bool filterReady=false;
    std::array<double,2> ic1{},ic2{};
    std::vector<float> detector;
    size_t cursor=0;
    void reset(){envelope=reduction=0.;ic1.fill(0.);ic2.fill(0.);filterReady=false;eqMix=mode=="eq"?1.:0.;}
    void stage(const float* pcm,int frames){detector.assign(pcm,pcm+frames);cursor=0;}
    void process(const float* l,const float* r,float* ol,float* or_,int frames,double rate){
        const double envAttack=-std::expm1(-1./(.001*rate)),envRelease=-std::expm1(-1./(.05*rate));
        const double a=-std::expm1(-1./(attack*.001*rate)),b=-std::expm1(-1./(release*.001*rate));
        const double smooth=-std::expm1(-1./(.01*rate));
        const bool bypass=bypassed.load(std::memory_order_relaxed);
        const double tg=std::tan(3.14159265358979323846*std::min(frequency,rate*.45)/rate),tk=1./q;
        if(!filterReady){g=tg;k=tk;filterReady=true;}
        for(int i=0;i<frames;++i){
            const double level=cursor<detector.size()?detector[cursor]:0.;++cursor;
            envelope+=(level>envelope?envAttack:envRelease)*(level-envelope);
            const double over=std::max(0.,20.*std::log10(std::max(1.e-12,envelope))-threshold);
            const double wanted=bypass?0.:
                mode=="ducker"?(over>0.?amount:0.):std::min(amount,over*(1.-1./ratio));
            reduction+=(bypass?smooth:(wanted>reduction?a:b))*(wanted-reduction);
            const double gain=std::pow(10.,-reduction/20.);
            g+=smooth*(tg-g);k+=smooth*(tk-k);eqMix+=smooth*((mode=="eq"?1.:0.)-eqMix);
            const double a1=1./(1.+g*(g+k)),a2=g*a1,a3=g*a2;
            const double in[2]={l[i],r[i]};double out[2];
            for(int ch=0;ch<2;++ch){
                const double v3=in[ch]-ic2[ch],v1=a1*ic1[ch]+a2*v3,v2=ic2[ch]+a2*ic1[ch]+a3*v3;
                ic1[ch]=2.*v1-ic1[ch];ic2[ch]=2.*v2-ic2[ch];
                out[ch]=(1.-eqMix)*in[ch]*gain+eqMix*(in[ch]-(1.-gain)*k*v1);
            }
            ol[i]=float(out[0]);or_[i]=float(out[1]);
        }
    }
    nlohmann::json state()const{return {{"version",1},{"bypassed",bypassed.load()},{"source",source},{"mode",mode},{"threshold_db",threshold},{"amount_db",amount},{"ratio",ratio},{"attack_ms",attack},{"release_ms",release},{"frequency_hz",frequency},{"q",q}};}
    void parameter(const std::string& key,const nlohmann::json& v){
        if(key=="source"){auto value=v.get<std::string>();if(value.size()>128||value.find('\0')!=std::string::npos)throw std::runtime_error("Invalid sidechain source");source=value;reset();return;}
        if(key=="mode"){auto value=v.get<std::string>();if(value!="compressor"&&value!="eq"&&value!="ducker")throw std::runtime_error("Invalid sidechain mode");mode=value;return;}
        double value=v.get<double>();if(!std::isfinite(value))throw std::runtime_error("Invalid sidechain parameter");
        if(key=="threshold_db")threshold=std::clamp(value,-60.,0.);
        else if(key=="amount_db")amount=std::clamp(value,0.,60.);
        else if(key=="ratio")ratio=std::clamp(value,1.,20.);
        else if(key=="attack_ms")attack=std::clamp(value,.1,500.);
        else if(key=="release_ms")release=std::clamp(value,5.,3000.);
        else if(key=="frequency_hz")frequency=std::clamp(value,20.,20000.);
        else if(key=="q")q=std::clamp(value,.3,10.);
        else throw std::runtime_error("Unknown sidechain parameter");
    }
    void restore(const nlohmann::json& s){
        if(!s.is_object())throw std::runtime_error("Invalid sidechain state");
        for(const auto* key:{"source","mode","threshold_db","amount_db","ratio","attack_ms","release_ms","frequency_hz","q"})if(s.contains(key))parameter(key,s[key]);
        if(s.contains("bypassed"))bypassed.store(s.at("bypassed").get<bool>());
        reset();
    }
};
