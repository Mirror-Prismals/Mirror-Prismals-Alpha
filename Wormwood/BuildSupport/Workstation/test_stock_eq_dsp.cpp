// Standalone DSP regression, no audio device or plugin SDK required:
// clang++ -O3 -std=c++17 -IAudio/Plugins/vendor \
//   BuildSupport/Workstation/test_stock_eq_dsp.cpp \
//   Audio/Plugins/native/StockEq.cpp -o /tmp/test_stock_eq_dsp
#include "../../Audio/Plugins/native/StockEq.h"
#include <chrono>
#include <cstring>
#include <iostream>
#include <limits>
#include <random>
#include <stdexcept>
#include <vector>

using namespace LShapingSystemLogic;
constexpr double pi=3.14159265358979323846;
void require(bool ok,const char* message) {if(!ok)throw std::runtime_error(message);}
void set(LShapingTrackState& s,float gain,float low,float high,int a,int b) {
    s.gainDb=gain;s.bands[0].frequencyHz=low;s.bands[1].frequencyHz=high;
    s.bands[0].slopeDbOct=a;s.bands[1].slopeDbOct=b;
}
void process(LShapingTrackState& s,std::vector<float>& x,int block,float rate=48000) {
    for(size_t i=0;i<x.size();i+=block)
        ProcessMono(s,x.data()+i,int(std::min<size_t>(block,x.size()-i)),rate,ProcessingPath::Realtime);
    require(s.realtime.invalidCoefficientSets==0,"coefficient synthesis failure");
    require(s.realtime.invalidSamples==0,"internal sample recovery");
    for(float v:x)require(std::isfinite(v),"nonfinite output");
}
double analogEdge(double f,double hz,double gain,int order) {
    if(f==0)return 0;
    const auto softplus=[](double x){return std::max(0.,x)+std::log1p(std::exp(-std::abs(x)));};
    const double x=2*order*std::log(f/hz),g=std::log(10.)*gain/20;
    return 10/std::log(10.)*(softplus(x+g)-softplus(x-g));
}

int main() try {
    // A vanishing quartic leading term is a legitimate root at infinity,
    // mapping to z=0, rather than a synthesis failure.
    const long double critical=-StockEqDesign::numerator[4]/StockEqDesign::denominator[4];
    for(int n:{1,3,5})for(long double delta:{-1e-18L,0.L,1e-18L}) {
        std::array<StockEqDesign::Pair,16> pairs{};
        require(StockEqDesign::pairs(critical+delta,n,pairs),"degree-reduction corner");
    }
    double maxCurveError=0,maxReciprocalError=0;
    int curveCases=0;
    for(float rate:{8000.f,44100.f,48000.f,96000.f,192000.f,384000.f}) {
        const float top=std::min(20000.f,rate*.475f);
        std::array<float,131> hz{},response{},inverse{};
        for(int i=0;i<129;++i)hz[i]=float(20*std::pow(std::min(20000.,rate*.5)/20,i/128.));
        hz[129]=0;hz[130]=rate*.5f;
        for(int placement=0;placement<3;++placement)for(float gain:{-24.f,-6.f,0.f,6.f,24.f})
        for(int a:{6,12,18,24,30,36,48})for(int b:{6,12,18,24,30,36,48}) {
            LShapingTrackState s;
            float low=placement==0?20.f:placement==1?180.f:top/1.01f;
            float high=placement==0?20.2f:placement==1?std::min(16000.f,top):top;
            set(s,gain,low,high,a,b);
            ResponseCurveDb(s,hz.data(),response.data(),int(hz.size()),rate);
            s.gainDb=-gain;ResponseCurveDb(s,hz.data(),inverse.data(),int(hz.size()),rate);
            for(size_t i=0;i<hz.size();++i) {
                const double ideal=analogEdge(hz[i],low,gain,a/6)-analogEdge(hz[i],high,gain,b/6);
                const double error=std::abs(response[i]-ideal);
                require(std::isfinite(response[i]),"nonfinite response curve");
                require(error<(hz[i]<=20000&&rate>=44100?.04:.16),"analog curve accuracy");
                if(hz[i]<=20000&&rate>=44100)maxCurveError=std::max(maxCurveError,error);
                maxReciprocalError=std::max(maxReciprocalError,std::abs(double(response[i]+inverse[i])));
            }
            ++curveCases;
        }
    }
    require(maxReciprocalError<2e-5,"boost/cut reciprocity");
    {
        LShapingTrackState s;std::vector<float> x(5000),original;
        for(size_t i=0;i<x.size();++i)x[i]=float(.2*std::sin(i*.071)+.1*std::sin(i*1.1));
        original=x;process(s,x,511);require(x==original,"neutral must be bit exact");
        set(s,24,20,6000,48,48);process(s,x,511);s.bypassed=true;x=original;
        process(s,x,511);for(size_t i=1000;i<x.size();++i)require(x[i]==original[i],"settled bypass");
        auto saved=Serialize(s);LShapingTrackState restored;Deserialize(restored,saved);
        require(Serialize(restored)==saved,"unchanged session roundtrip");
    }
    double maxSineError=0;
    for(float rate:{44100.f,96000.f})for(double f:{31.,997.,18000.}) {
        LShapingTrackState s;set(s,6,180,16000,12,12);
        const int warm=int(rate*2),measure=int(rate);
        std::vector<float> x(warm+measure);double inPower=0,outPower=0;
        for(int i=0;i<int(x.size());++i){x[i]=float(.1*std::sin(2*pi*f*i/rate));if(i>=warm)inPower+=double(x[i])*x[i];}
        process(s,x,257,rate);
        for(int i=warm;i<int(x.size());++i)outPower+=double(x[i])*x[i];
        const double measured=10*std::log10(outPower/inPower);
        maxSineError=std::max(maxSineError,std::abs(measured-ResponseDb(s,float(f),rate)));
    }
    require(maxSineError<.003,"PCM/response plot disagreement");
    double nullError=0;
    for(float rate:{44100.f,192000.f}) {
        LShapingTrackState boost,cut;
        set(boost,6,180,16000,48,48);set(cut,-6,180,16000,48,48);
        std::vector<float> x(32000),original;
        for(size_t i=0;i<x.size();++i)x[i]=float(.12*std::sin(i*.031)+.07*std::sin(i*1.731));
        original=x;process(boost,x,257,rate);process(cut,x,511,rate);
        for(size_t i=0;i<x.size();++i)nullError=std::max(nullError,std::abs(double(x[i])-original[i]));
    }
    require(nullError<2e-6,"PCM reciprocal null error");
    double dcError=0;
    {
        LShapingTrackState s;set(s,24,20,6000,6,12);
        std::vector<float> x(144000,1);process(s,x,511);
        s.bands[0].slopeDbOct=48;x.assign(24000,1);process(s,x,511);
        for(float v:x)dcError=std::max(dcError,std::abs(double(v)-1));
        require(dcError<1e-5,"cold slope transient returned");
    }
    double partitionError=0;
    std::vector<float> reference;
    for(int block:{1,7,16,32,511,2048}) {
        LShapingTrackState s;set(s,0,180,6000,12,12);std::vector<float> rendered;
        for(int event=0;event<5;++event) {
            if(event==1)set(s,12,3000,19000,48,6);
            if(event==2)set(s,-6,30,18000,18,48);
            if(event==3)s.bypassed=true;
            if(event==4){s.bypassed=false;set(s,0,180,6000,12,12);}
            std::vector<float> x(3001);
            for(size_t i=0;i<x.size();++i)x[i]=float(.1*std::sin((i+event*3001)*.12));
            process(s,x,block);rendered.insert(rendered.end(),x.begin(),x.end());
        }
        if(reference.empty())reference=rendered;
        for(size_t i=0;i<rendered.size();++i)partitionError=std::max(partitionError,std::abs(double(rendered[i])-reference[i]));
    }
    require(partitionError==0,"host partition changes automation");
    double stressPeak=0;
    std::mt19937 rng(76143);std::uniform_real_distribution<double> random(0,1);
    for(float rate:{8000.f,44100.f,48000.f,96000.f,192000.f,384000.f}) {
        LShapingTrackState s;
        for(int block=0;block<200;++block) {
            const float upper=std::min(20000.f,rate*.475f);
            float low=float(20*std::pow((upper/1.01)/20,random(rng)));
            float high=float(low*1.01*std::pow(upper/(low*1.01),random(rng)));
            const int slopes[]={6,12,18,24,30,36,48};
            set(s,float(48*random(rng)-24),low,high,slopes[rng()%7],slopes[rng()%7]);
            std::vector<float> x(128);
            for(int i=0;i<128;++i)x[i]=float(.05*std::sin((i+block*128)*.02)+.01*(random(rng)-.5));
            process(s,x,128,rate);for(float v:x)stressPeak=std::max(stressPeak,std::abs(double(v)));
        }
    }
    require(stressPeak<1,"excessive automation transient");
    // This measured fault test must be last: expected sanitization increments counters.
    {
        LShapingTrackState s;set(s,24,20,20000,6,6);std::vector<float> x(1024,std::numeric_limits<float>::max());
        x[0]=std::numeric_limits<float>::infinity();
        ProcessMono(s,x.data(),int(x.size()),48000,ProcessingPath::Realtime);
        for(float v:x)require(std::isfinite(v),"nonfinite input/overrange recovery");
        require(s.realtime.invalidSamples>0,"fault must be counted");
    }
    std::cout<<"PASS curve_cases="<<curveCases<<" max_audible_error_db="<<maxCurveError
        <<" reciprocal_error_db="<<maxReciprocalError<<" pcm_curve_error_db="<<maxSineError
        <<" pcm_null_error="<<nullError<<" dc_slope_error="<<dcError<<" partition_error="<<partitionError
        <<" stress_peak="<<stressPeak<<"\n";
    return 0;
} catch(const std::exception& e) {std::cerr<<"FAIL "<<e.what()<<"\n";return 1;}
