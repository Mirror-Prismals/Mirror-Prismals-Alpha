#pragma once
#include "StockEqDesign.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>

namespace StockEqDsp {
constexpr unsigned kOrders[7] = {1,2,3,4,5,6,8};
constexpr unsigned kMaxSos = 16, kQuantum = 128;
using Coeff = StockEqDesign::Coeff;
// Adjacent double lanes share coefficients while retaining independent audio
// histories. No reduced precision or fast-math is used. The portable fallback
// has the same arithmetic and layout for compilers without vector extensions.
#if (defined(__clang__) || defined(__GNUC__)) && !defined(STOCK_EQ_PORTABLE_STEREO)
using Stereo = double __attribute__((vector_size(16)));
#else
struct alignas(16) Stereo {
    double v[2]{};
    Stereo()=default;
    Stereo(double left,double right):v{left,right}{}
    double& operator[](unsigned i){return v[i];}
    double operator[](unsigned i)const{return v[i];}
    Stereo& operator+=(Stereo b){v[0]+=b[0];v[1]+=b[1];return *this;}
    friend Stereo operator+(Stereo a,Stereo b){return {a[0]+b[0],a[1]+b[1]};}
    friend Stereo operator-(Stereo a,Stereo b){return {a[0]-b[0],a[1]-b[1]};}
    friend Stereo operator*(double a,Stereo b){return {a*b[0],a*b[1]};}
};
#endif
struct Memory { Stereo x1{}, x2{}, y1{}, y2{}; };
using CoeffSet = std::array<Coeff,kMaxSos>;
// Required contract: stable finite coefficients; fixed 2*order section count;
// deterministic section pairing/order across ALL gain/frequency changes.
// Return false rather than installing an invalid coefficient set.
inline bool designEdge(double hz,double gainDb,unsigned order,double sampleRate,
                CoeffSet& result) {
    return StockEqDesign::edge(result,hz,gainDb,int(order),sampleRate);
}
struct Shelf {
    CoeffSet coeff{}, end{}, step{};
    std::array<Memory,kMaxSos> memory{};
    unsigned count=0;
};
struct Edge {
    std::array<Shelf,7> shelf{};
    std::array<double,7> mix{}, mixStep{};
    unsigned selected=1, fadeLeft=0;
};
struct Target {
    std::array<double,2> logHz{};
    std::array<unsigned,2> orderIndex{{1,1}};
    double gainDb=0;
    bool bypass=false;
};
struct Path {
    std::array<Edge,2> edge{};
    std::array<double,2> endpointLogHz{};
    double endpointGainDb=0, wet=1, sampleRate=0;
    unsigned phase=0, quantum=kQuantum;
    bool initialized=false, ramp=false;
    // Diagnostics are counters only; no logging on the processing path.
    unsigned long long invalidCoefficientSets=0, invalidSamples=0;
};

inline Coeff difference(const Coeff&a,const Coeff&b,double scale) {
    return {(a.b0-b.b0)*scale,(a.b1-b.b1)*scale,(a.b2-b.b2)*scale,
            (a.a1-b.a1)*scale,(a.a2-b.a2)*scale};
}
inline void advance(Coeff& c,const Coeff& s) {
    c.b0+=s.b0; c.b1+=s.b1; c.b2+=s.b2; c.a1+=s.a1; c.a2+=s.a2;
}
inline bool valid(const Coeff& c) {
    // Strict Schur triangle for z^2+a1*z+a2. Leave tolerance policy to provider.
    return std::isfinite(c.b0)&&std::isfinite(c.b1)&&std::isfinite(c.b2)
        &&std::isfinite(c.a1)&&std::isfinite(c.a2)
        &&std::abs(c.a2)<1 && 1+c.a1+c.a2>0 && 1-c.a1+c.a2>0;
}
inline bool build(std::array<std::array<CoeffSet,7>,2>& out,
           const std::array<double,2>& logHz,double gain,double sr) {
    for(unsigned e=0;e<2;++e) {
        const double hz=std::exp(logHz[e]);
        for(unsigned b=0;b<7;++b) {
            if(!designEdge(hz,e==0?gain:-gain,kOrders[b],sr,out[e][b]))return false;
            for(unsigned j=0;j<2*kOrders[b];++j)if(!valid(out[e][b][j]))return false;
        }
    }
    return true;
}
inline bool initialize(Path& p,const Target& t,double sr) {
    std::array<std::array<CoeffSet,7>,2> c;
    if(!build(c,t.logHz,t.gainDb,sr))return false;
    p={}; p.sampleRate=sr; p.endpointLogHz=t.logHz;
    p.quantum=unsigned(std::clamp(std::round(sr*kQuantum/48000.),1.,4096.));
    p.endpointGainDb=t.gainDb; p.wet=t.bypass?0:1; p.initialized=true;
    for(unsigned e=0;e<2;++e){
        p.edge[e].selected=t.orderIndex[e]; p.edge[e].mix[t.orderIndex[e]]=1;
        for(unsigned b=0;b<7;++b){auto& s=p.edge[e].shelf[b];
            s.count=2*kOrders[b]; s.coeff=c[e][b]; s.end=c[e][b];
        }
    }
    return true;
}
// Call once when a parameter snapshot arrives. Target must already be finite,
// clamped, with increasing edge frequencies and orderIndex<7.
inline void retargetSlopes(Path& p,const Target& t) {
    const unsigned duration=std::max(1u,unsigned(std::llround(.020*p.sampleRate)));
    for(unsigned e=0;e<2;++e){auto& edge=p.edge[e];
        if(edge.selected==t.orderIndex[e])continue;
        edge.selected=t.orderIndex[e]; edge.fadeLeft=duration;
        for(unsigned b=0;b<7;++b)
            edge.mixStep[b]=((b==edge.selected?1.:0.)-edge.mix[b])/duration;
    }
}
// Root solvers return unordered factors. Independently match numerator and
// denominator sections to the existing bank before interpolation; a static
// transfer function may be unchanged by a permutation, but its live histories
// are not. Hungarian matching gives the minimum total squared coefficient move.
inline std::array<unsigned,kMaxSos> assignment(const CoeffSet& before,const CoeffSet& after,unsigned count,bool numerator) {
    // Distinct strict row minima attain the global lower bound, so no search
    // is needed. Ties or competing rows keep the full Hungarian assignment.
    std::array<std::array<double,2>,kMaxSos> a{},b{};
    for(unsigned i=0;i<count;++i) {
        a[i]=numerator?std::array<double,2>{{before[i].b1/before[i].b0,before[i].b2/before[i].b0}}
                      :std::array<double,2>{{before[i].a1,before[i].a2}};
        b[i]=numerator?std::array<double,2>{{after[i].b1/after[i].b0,after[i].b2/after[i].b0}}
                      :std::array<double,2>{{after[i].a1,after[i].a2}};
    }
    std::array<std::array<double,kMaxSos>,kMaxSos> costs{};
    std::array<unsigned,kMaxSos> nearest{};
    std::array<bool,kMaxSos> taken{};
    bool independent=true;
    for(unsigned i=0;i<count;++i) {
        double best=std::numeric_limits<double>::infinity();bool unique=true;
        for(unsigned j=0;j<count;++j) {
            const double d1=b[j][0]-a[i][0],d2=b[j][1]-a[i][1];
            const double cost=d1*d1+d2*d2;
            costs[i][j]=cost;
            if(cost<best){best=cost;nearest[i]=j;unique=true;}
            else if(cost==best)unique=false;
        }
        if(!unique||taken[nearest[i]])independent=false;
        taken[nearest[i]]=true;
    }
    if(independent)return nearest;
    std::array<double,kMaxSos+1> u{},v{};
    std::array<unsigned,kMaxSos+1> p{},way{};
    for(unsigned i=1;i<=count;++i) {
        p[0]=i;unsigned j0=0;
        std::array<double,kMaxSos+1> best;best.fill(std::numeric_limits<double>::infinity());
        std::array<bool,kMaxSos+1> used{};
        do {
            used[j0]=true;const unsigned i0=p[j0];
            double delta=std::numeric_limits<double>::infinity();unsigned j1=0;
            for(unsigned j=1;j<=count;++j)if(!used[j]) {
                const double cost=costs[i0-1][j-1]-u[i0]-v[j];
                if(cost<best[j]){best[j]=cost;way[j]=j0;}
                if(best[j]<delta){delta=best[j];j1=j;}
            }
            for(unsigned j=0;j<=count;++j) {
                if(used[j]){u[p[j]]+=delta;v[j]-=delta;}
                else best[j]-=delta;
            }
            j0=j1;
        }while(p[j0]!=0);
        do {const unsigned j1=way[j0];p[j0]=p[j1];j0=j1;}while(j0);
    }
    std::array<unsigned,kMaxSos> result{};
    for(unsigned j=1;j<=count;++j)result[p[j]-1]=j-1;
    return result;
}
inline void alignSections(CoeffSet& next,const CoeffSet& before,unsigned count) {
    const auto poles=assignment(before,next,count,false),zeros=assignment(before,next,count,true);
    const auto source=next;
    for(unsigned j=0;j<count;++j) {
        const auto& a=source[poles[j]];const auto& b=source[zeros[j]];
        const double z1=b.b1/b.b0,z2=b.b2/b.b0;
        const double g=(1+a.a1+a.a2)/(1+z1+z2);
        next[j]={g,g*z1,g*z2,a.a1,a.a2};
    }
}
// This clock persists across host calls; never reset phase at a block boundary.
// An event between ticks is picked up within about 2.7 ms at every normal
// sample rate. Equal absolute-sample event schedules remain partition invariant.
inline void beginInterval(Path& p,const Target& t) {
    bool moving=std::abs(t.gainDb-p.endpointGainDb)>0;
    for(unsigned e=0;e<2;++e)moving|=std::abs(t.logHz[e]-p.endpointLogHz[e])>0;
    if(!moving){p.ramp=false;return;}
    const double seconds=double(p.quantum)/p.sampleRate;
    const double alpha=-std::expm1(-seconds/.018);
    // Extreme jumps must not pump energy into moving low-frequency poles.
    // Small mastering adjustments retain the 18 ms exponential response.
    constexpr double maxGainDbPerSecond=480, maxOctavesPerSecond=80;
    auto hz=p.endpointLogHz; double gain=p.endpointGainDb;
    gain += std::clamp(alpha*(t.gainDb-gain),-maxGainDbPerSecond*seconds,maxGainDbPerSecond*seconds);
    if(std::abs(t.gainDb-gain)<1e-7)gain=t.gainDb;
    for(unsigned e=0;e<2;++e){hz[e]+=std::clamp(alpha*(t.logHz[e]-hz[e]),-maxOctavesPerSecond*std::log(2.)*seconds,maxOctavesPerSecond*std::log(2.)*seconds);
        if(std::abs(t.logHz[e]-hz[e])<1e-8)hz[e]=t.logHz[e];}
    std::array<std::array<CoeffSet,7>,2> end;
    if(!build(end,hz,gain,p.sampleRate)){
        ++p.invalidCoefficientSets; p.ramp=false; return; // retain last valid set
    }
    for(unsigned e=0;e<2;++e)for(unsigned b=0;b<7;++b){auto& s=p.edge[e].shelf[b];
        alignSections(end[e][b],s.coeff,s.count);
        s.end=end[e][b];
        for(unsigned j=0;j<s.count;++j)s.step[j]=difference(s.end[j],s.coeff[j],1./p.quantum);
    }
    p.endpointLogHz=hz; p.endpointGainDb=gain; p.ramp=true;
}
inline void clearChannel(Shelf& s,unsigned ch) {
    for(auto& m:s.memory)m.x1[ch]=m.x2[ch]=m.y1[ch]=m.y2[ch]=0;
}
inline double filter(double x,Shelf& s,unsigned ch,bool& healthy) {
    for(unsigned j=0;j<s.count;++j){const auto& c=s.coeff[j];auto& z=s.memory[j];
        // DF1 histories are actual input/output samples and keep their meaning
        // when coefficients change. Pair cancellation for exact cold unity.
        const double y=c.b0*x+(c.b1*z.x1[ch]-c.a1*z.y1[ch])+(c.b2*z.x2[ch]-c.a2*z.y2[ch]);
        if(!std::isfinite(y)) {clearChannel(s,ch);healthy=false;return 0;}
        z.x2[ch]=z.x1[ch];z.x1[ch]=x;z.y2[ch]=z.y1[ch];z.y1[ch]=std::abs(y)<1e-24?0:y;x=y;
    }
    return x;
}
inline Stereo filterStereo(Stereo x,Shelf& s,bool* healthy) {
    for(unsigned j=0;j<s.count;++j){const auto& c=s.coeff[j];auto& z=s.memory[j];
        Stereo y=c.b0*x+(c.b1*z.x1-c.a1*z.y1)+(c.b2*z.x2-c.a2*z.y2);
        // A bad lane clears only its own history. With that lane cleared,
        // remaining sections produce zero, matching the scalar early return.
        for(unsigned ch=0;ch<2;++ch)if(!std::isfinite(y[ch])){clearChannel(s,ch);healthy[ch]=false;x[ch]=0;y[ch]=0;}
        z.x2=z.x1;z.x1=x;z.y2=z.y1;z.y1=y;
        for(unsigned ch=0;ch<2;++ch)if(std::abs(y[ch])<1e-24)z.y1[ch]=0;
        x=y;
    }
    return x;
}
inline double edgeSample(Edge& edge,double x,bool right,bool& healthy) {
    double y=0;
    // Every order remains warm even when its mix weight is exactly zero.
    for(unsigned b=0;b<7;++b){auto& s=edge.shelf[b];
        const double v=filter(x,s,right?1:0,healthy);y+=edge.mix[b]*v;
    }
    return y;
}
inline Stereo edgeStereo(Edge& edge,Stereo x,bool* healthy) {
    Stereo y{};
    // Unselected slopes remain warm, just as in the mono path.
    for(unsigned b=0;b<7;++b)y+=edge.mix[b]*filterStereo(x,edge.shelf[b],healthy);
    return y;
}
inline void advanceMix(Edge& e) {
    if(!e.fadeLeft)return;
    if(--e.fadeLeft==0){e.mix.fill(0);e.mix[e.selected]=1;e.mixStep.fill(0);}
    else for(unsigned b=0;b<7;++b)e.mix[b]+=e.mixStep[b];
}
// Stereo and mono share the same clock. Switching mono/stereo midstream requires
// an explicit policy for the dormant right channel; ordinary plugin use is stereo.
inline void process(Path& p,const Target& target,float* left,float* right,int frames,double sr) {
    if(!left||frames<=0||!std::isfinite(sr)||sr<100)return;
    if(!p.initialized||p.sampleRate!=sr)if(!initialize(p,target,sr)){++p.invalidCoefficientSets;return;}
    retargetSlopes(p,target);
    const double targetWet=target.bypass?0:1,wetStep=1./(.010*sr);
    for(int i=0;i<frames;++i){
        if(p.phase==0)beginInterval(p,target);
        // Settled coefficients are never recomputed or stepped. All banks must
        // still process samples to preserve their history for future selection.
        if(p.ramp){for(auto& e:p.edge)for(auto& s:e.shelf){
            for(unsigned j=0;j<s.count;++j){
                if(p.phase+1==p.quantum){s.coeff[j]=s.end[j];}
                else {advance(s.coeff[j],s.step[j]);}
            }
        }}
        p.wet+=std::clamp(targetWet-p.wet,-wetStep,wetStep);
        const auto sample=[&](float in,bool rightChannel){
            if(!std::isfinite(in)){++p.invalidSamples;in=0;}
            // Keep intermediate edge output double: no extra rounding between shelves.
            bool healthy=true;
            double wet=edgeSample(p.edge[0],double(in),rightChannel,healthy);
            wet=edgeSample(p.edge[1],wet,rightChannel,healthy);
            const double out=double(in)+p.wet*(wet-double(in));
            if(!healthy)++p.invalidSamples;
            if(!std::isfinite(out)||std::abs(out)>std::numeric_limits<float>::max()) {
                ++p.invalidSamples;
                for(auto& e:p.edge)for(auto& s:e.shelf)clearChannel(s,rightChannel?1:0);
                return 0.f;
            }
            return float(out);
        };
        if(right) {
            Stereo dry{left[i],right[i]};
            for(unsigned ch=0;ch<2;++ch)if(!std::isfinite(dry[ch])){++p.invalidSamples;dry[ch]=0;}
            bool healthy[2]={true,true};
            auto wet=edgeStereo(p.edge[0],dry,healthy);
            wet=edgeStereo(p.edge[1],wet,healthy);
            auto out=dry+p.wet*(wet-dry);
            for(unsigned ch=0;ch<2;++ch){
                if(!healthy[ch])++p.invalidSamples;
                if(!std::isfinite(out[ch])||std::abs(out[ch])>std::numeric_limits<float>::max()){
                    ++p.invalidSamples;for(auto& e:p.edge)for(auto& s:e.shelf)clearChannel(s,ch);out[ch]=0;
                }
            }
            left[i]=float(out[0]);right[i]=float(out[1]);
        } else left[i]=sample(left[i],false);
        for(auto& e:p.edge)advanceMix(e);
        if(++p.phase==p.quantum)p.phase=0;
    }
}
} // namespace StockEqDsp
