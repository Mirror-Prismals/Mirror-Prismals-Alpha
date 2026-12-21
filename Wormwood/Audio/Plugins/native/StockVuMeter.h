#pragma once
#include <atomic>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include "json.hpp"

// All filters run on a measurement tap. Stereo audio and its timing are
// unchanged. Only published readings and the reset request cross threads.
struct StockVuMeter {
    std::atomic<bool> bypassed{false};
private:
    struct Biquad {
        double b0=1.,b1=0.,b2=0.,a1=0.,a2=0.,z1=0.,z2=0.;
        double tick(double x) {
            const double y=b0*x+z1;
            z1=b1*x-a1*y+z2;
            z2=b2*x-a2*y;
            return y;
        }
    };
    static constexpr double pi=3.14159265358979323846;
    struct KWeight {
        Biquad shelf,highPass;
        // BS.1770 pre-filter and RLB weighting, rewarped for the host rate.
        void prepare(double hz) {
            const double k=std::tan(pi*1681.974450955533/hz);
            const double d=k/.7071752369554196, a=1.+d+k*k;
            const double v=std::pow(10.,3.999843853973347/20.);
            const double m=std::pow(v,.4996667741545416);
            shelf={(v+m*d+k*k)/a,2.*(k*k-v)/a,(v-m*d+k*k)/a,
                   2.*(k*k-1.)/a,(1.-d+k*k)/a};
            const double h=std::tan(pi*38.13547087602444/hz);
            const double q=h/.5003270373238773, b=1.+q+h*h;
            highPass={1.,-2.,1.,2.*(h*h-1.)/b,(1.-q+h*h)/b};
        }
        double power(double x) {
            const double y=highPass.tick(shelf.tick(x));
            return y*y;
        }
    } channels[2];

    // Include original sample peaks and the three intersample phases.
    // Duplicated history keeps every FIR read contiguous across callbacks.
    static constexpr int taps=48;
    struct Interpolator {
        double coefficients[3][taps]{};
        Interpolator() {
            for(int phase=0;phase<3;++phase){
                double sum=0.;
                for(int j=0;j<taps;++j){
                    const double x=j-(taps/2-1)-(phase+1)*.25;
                    const double w=.42+.50*std::cos(2.*pi*x/taps)+.08*std::cos(4.*pi*x/taps);
                    sum+=coefficients[phase][j]=w*std::sin(pi*x)/(pi*x);
                }
                for(double& c:coefficients[phase])c/=sum;
            }
        }
    } kernel;
    struct History {
        double samples[taps*2]{};
        int head=0;
        double peak(double x,const Interpolator& fir) {
            if(--head<0)head=taps-1;
            samples[head]=samples[head+taps]=x;
            const double* src=samples+head;
            double p=std::abs(x);
            for(const auto& phase:fir.coefficients) {
                double y=0.;
                for(int j=0;j<taps;++j)y+=phase[j]*src[j];
                p=std::max(p,std::abs(y));
            }
            return p;
        }
    } histories[2];

    // 400 ms windows, 75% overlap. The histogram retains exact power sums
    // and counts while bounding storage. Only the gate is binned (0.05 LU).
    struct Bucket {
        double sum=0.;
        std::uint64_t count=0;
    };
    std::array<Bucket,2401> gated{};
    Bucket absolute;
    double slices[4]{},slicePower=0.,rate=0.,smoothed=0.,maxPeak=0.;
    int sliceFrames=0,frames=0,head=0,used=0;
    std::atomic<float> energy{0.f},momentary{-120.f},integrated{-120.f},peakHeld{0.f};
    std::atomic<bool> pendingReset{false};

    static double lufs(double power) {
        return std::max(-120.,-.691+10.*std::log10(std::max(1.e-12,power)));
    }
    void finishSlice() {
        slices[head]=slicePower/sliceFrames;
        slicePower=0.;frames=0;head=(head+1)%4;
        if(used<4&&++used<4)return;
        const double power=(slices[0]+slices[1]+slices[2]+slices[3])*.25;
        const double loudness=lufs(power);
        momentary.store(float(loudness),std::memory_order_relaxed);
        if(loudness < -70.)return;
        const auto index=std::min(gated.size()-1,std::size_t((loudness+70.)*20.));
        gated[index].sum+=power;++gated[index].count;
        absolute.sum+=power;++absolute.count;
        const double threshold=std::max(-70.,lufs(absolute.sum/absolute.count)-10.);
        Bucket included;
        for(auto i=std::size_t((threshold+70.)*20.+.5);i<gated.size();++i){
            included.sum+=gated[i].sum;
            included.count+=gated[i].count;
        }
        if(included.count)integrated.store(float(lufs(included.sum/included.count)),std::memory_order_relaxed);
    }
    void clearReadings(){
        energy.store(0.f,std::memory_order_relaxed);
        momentary.store(-120.f,std::memory_order_relaxed);
        integrated.store(-120.f,std::memory_order_relaxed);
        peakHeld.store(0.f,std::memory_order_relaxed);
    }
public:
    void reset(){
        smoothed=maxPeak=slicePower=0.;
        frames=used=head=0;
        absolute={};gated.fill({});
        for(auto& history:histories)history={};
        for(auto& channel:channels)channel={};
        rate=0.;
        clearReadings();
    }
    void requestReset(){
        // Give immediate feedback even when the transport is stopped.
        pendingReset.store(true,std::memory_order_release);
        clearReadings();
    }
    void process(const float* l,const float* r,float* ol,float* or_,int n,double hz){
        if(!std::isfinite(hz)||hz<8000.||hz>768000.)hz=48000.;
        if(pendingReset.exchange(false,std::memory_order_acquire)||rate!=hz){
            reset();rate=hz;
            sliceFrames=int(std::round(hz*.1));
            for(auto& channel:channels)channel.prepare(rate);
        }
        const bool off=bypassed.load(std::memory_order_relaxed);
        double sum=0.;
        for(int i=0;i<n;++i){
            const float a=l[i],b=r[i];ol[i]=a;or_[i]=b;
            if(off)continue;
            const double x=std::isfinite(a)?a:0., y=std::isfinite(b)?b:0.;
            maxPeak=std::max(maxPeak,std::max(histories[0].peak(x,kernel),histories[1].peak(y,kernel)));
            sum+=.5*(x*x+y*y);
            slicePower+=channels[0].power(x)+channels[1].power(y);
            if(++frames==sliceFrames)finishSlice();
        }
        // Keep the original Real Summer 150 ms mean-square needle.
        if(n>0){const double d=std::exp(-n/(rate*.15));smoothed=smoothed*d+(sum/n)*(1.-d);}
        energy.store(float(smoothed),std::memory_order_relaxed);
        peakHeld.store(float(maxPeak),std::memory_order_relaxed);
    }
    double dbfs()const{return 10.*std::log10(std::max(1.e-12f,energy.load(std::memory_order_relaxed)));}
    void addReadings(nlohmann::json& row)const{
        const double p=peakHeld.load(std::memory_order_relaxed);
        row["momentary_lufs"]=momentary.load(std::memory_order_relaxed);
        row["integrated_lufs"]=integrated.load(std::memory_order_relaxed);
        row["true_peak_dbtp"]=20.*std::log10(std::max(p,1.e-6));
        row["clipped"]=p>=1.;
    }
    nlohmann::json state()const{return {{"version",1},{"bypassed",bypassed.load()}};}
    void restore(const nlohmann::json& s){bypassed.store(s.value("bypassed",false));reset();}
};
