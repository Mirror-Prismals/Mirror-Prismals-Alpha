#pragma once
#include "StockEq.h"
#include <algorithm>
#include <cmath>

// The Mac and portable racks must agree on stable CC IDs, normalized values,
// manual state and the effective settings for the current span of samples.
namespace StockEqAutomation {
using Json=nlohmann::json;
inline Json parameters() {
    constexpr const char* labels[]={"GAIN","LOW HZ","HIGH HZ","LOW SLOPE","HIGH SLOPE","BYPASS"};
    Json out=Json::array();
    for(uint32_t id=0;id<6;++id)
        out.push_back({{"id",id},{"label",labels[id]},{"writable",true}});
    return out;
}
constexpr int slopeChoices[]={6,12,18,24,30,36,48};
// Authored settings survive transient automation. Saving or cloning a song
// must not capture the last CC sample as its new manual starting value.
struct Controls {
    float gainDb=0;
    std::array<float,2> hz{{180,6000}};
    std::array<int,2> slopes{{12,12}};
    bool bypassed=false,linearPhase=false;
    void capture(const LShapingTrackState& s) {
        gainDb=s.gainDb.load();bypassed=s.bypassed.load();linearPhase=s.linearPhase.load();
        for(unsigned e=0;e<2;++e){hz[e]=s.bands[e].frequencyHz.load();slopes[e]=s.bands[e].slopeDbOct.load();}
    }
    void apply(LShapingTrackState& s)const {
        s.gainDb.store(gainDb);s.bypassed.store(bypassed);s.linearPhase.store(linearPhase);
        for(unsigned e=0;e<2;++e){s.bands[e].frequencyHz.store(hz[e]);s.bands[e].slopeDbOct.store(slopes[e]);}
    }
    Json serialize()const {
        return {{"version",2},{"bypassed",bypassed},{"linear_phase",linearPhase},{"gain_db",gainDb},
            {"edges",Json::array({{{"frequency_hz",hz[0]},{"slope_db_oct",slopes[0]}},
                                 {{"frequency_hz",hz[1]},{"slope_db_oct",slopes[1]}}})}};
    }

    double normalized(uint32_t id, double rate) const {
        if(id==0)return (gainDb+24.)/48.;
        if(id==1||id==2){
            const double upper=std::min(20000.,rate*.475);
            return std::clamp(std::log(hz[id-1]/20.)/std::log(upper/20.),0.,1.);
        }
        if(id==3||id==4){
            for(int i=0;i<7;++i)if(slopeChoices[i]==slopes[id-3])return (i+.5)/7.;
        }
        if(id==5)return bypassed?1.:0.;
        return -1.;
    }
};
inline bool automate(LShapingTrackState& eq,uint32_t parameter,double value,double rate) {
    if(!std::isfinite(value)||value<0.||value>1.)return false;
    const double upper=std::min(20000.,rate*.475);
    if(parameter==0)eq.gainDb.store(float(-24.+48.*value));
    else if(parameter==1||parameter==2){
        const int edge=parameter-1;
        const double floor=edge?std::min(double(eq.bands[0].frequencyHz.load())*1.01,upper):20.;
        const double ceiling=edge?upper:std::min(double(eq.bands[1].frequencyHz.load())/1.01,upper/1.01);
        eq.bands[edge].frequencyHz.store(float(std::clamp(20.*std::pow(upper/20.,value),floor,std::max(floor,ceiling))));
    }else if(parameter==3||parameter==4){
        eq.bands[parameter-3].slopeDbOct.store(slopeChoices[std::min(6,int(value*7))]);
    }else if(parameter==5)eq.bypassed.store(value>=.5);
    else return false;
    return true;
}
} // namespace StockEqAutomation
