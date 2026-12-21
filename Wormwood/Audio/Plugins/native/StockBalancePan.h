#pragma once
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <string>
#include "json.hpp"

// A stereo balance attenuates the opposite channel without crossing signals.
// Stereo pan moves the opposite source toward the chosen side with equal-power
// gains. At either end both sources reach that output; center is exact identity.
// Correlated stereo can gain level when combined, so preserve floating-point
// headroom rather than clipping or inserting an undocumented limiter.
struct StockBalancePan {
    std::atomic<bool> bypassed{false};
    std::atomic<bool> panMode{false};
    std::atomic<double> position{0.};
    std::array<double,4> matrix{{1.,0.,0.,1.}};
    bool initialized=false;
    std::atomic<bool> mono{false},invertLeft{false},invertRight{false};
    std::array<double,4> target()const {
        if(bypassed.load())return {{1.,0.,0.,1.}};
        auto m=panMatrix();
        // Invert source channels before folding down so the mono check can
        // also reveal anti-phase content. Unity for centered dual mono.
        if(invertLeft.load()){m[0]*=-1.;m[2]*=-1.;}
        if(invertRight.load()){m[1]*=-1.;m[3]*=-1.;}
        if(mono.load()){m[0]=m[2]=.5*(m[0]+m[2]);m[1]=m[3]=.5*(m[1]+m[3]);}
        return m;
    }
    std::array<double,4> panMatrix()const {
        if(bypassed.load(std::memory_order_relaxed))return {{1.,0.,0.,1.}};
        const double value=position.load(std::memory_order_relaxed);
        const double p=std::isfinite(value)?std::clamp(value,-1.,1.):0.;
        if(!panMode.load(std::memory_order_relaxed))
            return {{1.-std::max(0.,p),0.,0.,1.+std::min(0.,p)}};
        const double angle=std::abs(p)*1.57079632679489661923;
        const double stay=std::abs(p)==1.?0.:std::cos(angle), cross=std::sin(angle);
        return p<0.?std::array<double,4>{{1.,cross,0.,stay}}:std::array<double,4>{{stay,0.,cross,1.}};
    }
    void reset(){matrix=target();initialized=true;}
    void process(const float* left,const float* right,float* outLeft,float* outRight,int frames,double rate){
        if(!initialized)reset();
        const auto wanted=target();
        const double smoothing=-std::expm1(-1./(.01*rate));
        for(int i=0;i<frames;++i){
            for(size_t j=0;j<matrix.size();++j){
                matrix[j]+=smoothing*(wanted[j]-matrix[j]);
                if(std::abs(wanted[j]-matrix[j])<1.e-12)matrix[j]=wanted[j];
            }
            const double l=left[i],r=right[i];
            outLeft[i]=float(matrix[0]*l+matrix[1]*r);
            outRight[i]=float(matrix[2]*l+matrix[3]*r);
        }
    }
    nlohmann::json state()const{return {{"version",1},{"bypassed",bypassed.load()},{"mode",panMode.load()?"pan":"balance"},{"position",position.load()},{"mono",mono.load()},{"invert_left",invertLeft.load()},{"invert_right",invertRight.load()}};}
    void parameter(const std::string& key,const nlohmann::json& v){
        if(key=="mono")mono.store(v.get<bool>());
        else if(key=="invert_left")invertLeft.store(v.get<bool>());
        else if(key=="invert_right")invertRight.store(v.get<bool>());
        else if(key=="mode"&&(v=="pan"||v=="balance"))panMode.store(v=="pan");
        else if(key=="position"&&v.is_number()&&std::isfinite(v.get<double>()))position.store(std::clamp(v.get<double>(),-1.,1.));
        else throw std::runtime_error("Invalid balance/pan parameter");
    }
    void restore(const nlohmann::json& s){
        if(!s.is_object())return;
        if(s.contains("bypassed")&&s["bypassed"].is_boolean())bypassed.store(s["bypassed"].get<bool>());
        mono.store(s.value("mono",false));invertLeft.store(s.value("invert_left",false));invertRight.store(s.value("invert_right",false));
        panMode.store(s.value("mode",std::string("balance"))=="pan");
        if(s.contains("position")&&s["position"].is_number()){
            const double value=s["position"].get<double>();
            position.store(std::isfinite(value)?std::clamp(value,-1.,1.):0.);
        }
        reset();
    }
};
