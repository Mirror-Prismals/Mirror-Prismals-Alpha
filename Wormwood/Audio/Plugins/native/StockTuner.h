#pragma once
#include <array>
#include <atomic>
#include <algorithm>
#include <cmath>
#include "json.hpp"

// Analysis only: no allocation, locks, or audio modification in process().
// Correlation work is spread across samples rather than burst at a block edge.
struct StockTuner {
    std::atomic<bool> bypassAtomic{false};
    int divisions=12;
    double reference=440., frequency=0., confidence=0., rate=0.;
    std::array<double,1024> capture{}, captureRight{}, window{};
    std::array<double,440> correlation{};
    int position=0, filled=0, phase=0, decimation=1, lag=0, maxLag=0;
    double sum=0., sumRight=0.;
    void reset() { capture.fill(0.);captureRight.fill(0.);window.fill(0.);correlation.fill(0.);position=filled=phase=lag=0;sum=sumRight=frequency=confidence=0.; }
    void finish() {
        double best=0.;
        for(int i=2;i<maxLag;++i) if(correlation[i]>correlation[i-1]&&correlation[i]>=correlation[i+1])best=std::max(best,correlation[i]);
        frequency=confidence=0.;
        if(best<.8)return;
        for(int i=2;i<maxLag;++i) {
            double b=correlation[i];
            if(b<.8||b<best*.93||b<=correlation[i-1]||b<correlation[i+1])continue;
            double a=correlation[i-1],c=correlation[i+1],den=a-2*b+c;
            double offset=std::abs(den)>1.e-12?.5*(a-c)/den:0.;
            double hz=(rate/decimation)/(i+std::clamp(offset,-.5,.5));
            if(hz>=27.5&&hz<=2000.){frequency=hz;confidence=b;return;}
        }
    }
    void process(const float* left,const float* right,int frames,double sampleRate) {
        if(rate!=sampleRate){rate=sampleRate;decimation=std::max(1,int(std::ceil(rate/12000.)));reset();}
        if(bypassAtomic.load()){frequency=confidence=0.;return;}
        for(int n=0;n<frames;++n) {
            sum+=std::isfinite(left[n])?left[n]:0.;
            sumRight+=std::isfinite(right[n])?right[n]:0.;
            if(++phase<decimation)continue;
            capture[position]=sum/decimation;captureRight[position++]=sumRight/decimation;
            phase=0;sum=sumRight=0.;
            if(position==1024)position=0;
            filled=std::min(1024,filled+1);
            if(lag>0){
                double xy=0.,xx=0.,yy=0.;
                for(int j=0;j<512;++j){double a=window[j],b=window[j+lag];xy+=a*b;xx+=a*a;yy+=b*b;}
                correlation[lag]=(xx+yy)>1.e-7?2.*xy/(xx+yy):0.;
                if(++lag>maxLag){finish();lag=0;}
            }
            if(filled==1024 && position%512==0 && lag==0){
                // Select one complete channel per analysis window. Summing can
                // cancel stereo; per-sample channel switching can invent harmonics.
                double energyLeft=0.,energyRight=0.;
                for(int j=0;j<1024;++j){energyLeft+=capture[j]*capture[j];energyRight+=captureRight[j]*captureRight[j];}
                const auto& channel=energyLeft>=energyRight?capture:captureRight;
                double mean=0.;for(double v:channel)mean+=v;mean/=1024.;
                for(int j=0;j<1024;++j)window[j]=channel[(position+j)%1024]-mean;
                maxLag=std::min(438,int(rate/decimation/27.5)+1);lag=1;
            }
        }
    }
    nlohmann::json state()const{return {{"version",1},{"bypassed",bypassAtomic.load()},{"divisions",divisions},{"reference_hz",reference}};}
    void restore(const nlohmann::json& s){
        if(!s.is_object())return;
        if(s.contains("bypassed")&&s["bypassed"].is_boolean())bypassAtomic.store(s["bypassed"].get<bool>());
        if(s.contains("divisions")&&s["divisions"].is_number_integer())divisions=std::clamp(s["divisions"].get<int>(),5,96);
        if(s.contains("reference_hz")&&s["reference_hz"].is_number()){double r=s["reference_hz"].get<double>();if(std::isfinite(r))reference=std::clamp(r,400.,480.);}
        reset();
    }
};
