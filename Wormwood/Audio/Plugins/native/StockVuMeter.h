#pragma once
#include <atomic>
#include <algorithm>
#include <cmath>
#include "json.hpp"

// Real Summer's stereo mean-square indication, 150 ms integration.
// Audio is copied verbatim: no gain, latency, filtering or tape processing.
struct StockVuMeter {
    std::atomic<bool> bypassed{false};
    std::atomic<float> energy{0.f};
    double smoothed=0.;
    void reset(){smoothed=0.;energy.store(0.f,std::memory_order_relaxed);}
    void process(const float* l,const float* r,float* ol,float* or_,int n,double rate){
        const double decay=std::exp(-1./(std::max(1.,rate)*.15));
        const bool off=bypassed.load(std::memory_order_relaxed);
        double sum=0.;
        for(int i=0;i<n;++i){
            const float a=l[i],b=r[i];ol[i]=a;or_[i]=b;
            if(!off){if(std::isfinite(a))sum+=double(a)*a*.5;if(std::isfinite(b))sum+=double(b)*b*.5;}
        }
        if(n>0){const double d=std::pow(decay,n);smoothed=smoothed*d+(sum/n)*(1.-d);}
        energy.store(float(smoothed),std::memory_order_relaxed);
    }
    double dbfs()const{return 10.*std::log10(std::max(1.e-12f,energy.load(std::memory_order_relaxed)));}
    nlohmann::json state()const{return {{"version",1},{"bypassed",bypassed.load()}};}
    void restore(const nlohmann::json& s){bypassed.store(s.value("bypassed",false));reset();}
};
