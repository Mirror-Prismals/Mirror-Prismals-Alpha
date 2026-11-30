#pragma once
#include "StockEqDsp.h"
#include <complex>

namespace StockEqDsp {
// Symmetric 8193-tap FIR, uniformly partitioned into 256-sample blocks.
// All storage is prepared on the control thread. Transform work is bounded;
// the device callback only consumes the host's prepared PCM queue.
struct LinearPath {
    static constexpr unsigned block=256, fftSize=512, taps=8193;
    static constexpr unsigned partitions=(taps+block-1)/block;
    static constexpr unsigned designSize=16384, latency=(taps-1)/2+block;
    using Complex=std::complex<double>;
    using Spectrum=std::array<Complex,fftSize>;
    std::array<Spectrum,partitions> kernel{}, desired{};
    std::array<std::array<Spectrum,partitions>,2> history{};
    std::array<std::array<double,block>,2> input{}, output{}, overlap{};
    std::array<std::array<double,latency>,2> dry{};
    std::array<Complex,designSize> design{};
    Spectrum work{};
    Target previous{};
    double sampleRate=0, wet=1;
    unsigned position=0, head=0, dryPosition=0;
    bool initialized=false, kernelReady=false;

    template<size_t N> static void fft(std::array<Complex,N>& data,bool inverse) {
        constexpr double pi=3.14159265358979323846;
        for(size_t i=1,j=0;i<N;++i){size_t bit=N>>1;for(;j&bit;bit>>=1)j^=bit;j^=bit;if(i<j)std::swap(data[i],data[j]);}
        for(size_t length=2;length<=N;length<<=1){
            const Complex step=std::polar(1.,(inverse?2.:-2.)*pi/double(length));
            for(size_t start=0;start<N;start+=length){Complex w=1;
                for(size_t j=0;j<length/2;++j){const auto a=data[start+j],b=w*data[start+j+length/2];
                    data[start+j]=a+b;data[start+j+length/2]=a-b;w*=step;}
            }
        }
        if(inverse)for(auto& value:data)value/=double(N);
    }
    void reset() {
        for(auto& channel:history)for(auto& spectrum:channel)spectrum.fill({});
        for(auto* buffer:{&input,&output,&overlap})for(auto& channel:*buffer)channel.fill(0);
        for(auto& channel:dry)channel.fill(0);
        position=head=dryPosition=0;initialized=false;kernelReady=false;sampleRate=0;
    }
    bool update(const Target& t,double sr) {
        if(kernelReady&&sr==sampleRate&&t.logHz==previous.logHz&&t.orderIndex==previous.orderIndex&&t.gainDb==previous.gainDb)return true;
        std::array<CoeffSet,2> curves;
        for(unsigned e=0;e<2;++e)if(!designEdge(std::exp(t.logHz[e]),e?-t.gainDb:t.gainDb,kOrders[t.orderIndex[e]],sr,curves[e]))return false;
        constexpr double pi=3.14159265358979323846;
        // Sample the very same minimum-phase magnitude, discard its phase,
        // then shift/window its even impulse into a causal symmetric kernel.
        for(unsigned k=0;k<=designSize/2;++k){
            const auto z=std::polar(1.,-2*pi*k/designSize);Complex response=1.;
            for(unsigned e=0;e<2;++e)for(unsigned j=0;j<2*kOrders[t.orderIndex[e]];++j){const auto& c=curves[e][j];response*=(c.b0+c.b1*z+c.b2*z*z)/(1.+c.a1*z+c.a2*z*z);}
            const double magnitude=std::abs(response);
            if(!std::isfinite(magnitude))return false;
            design[k]=magnitude;if(k&&k<designSize/2)design[designSize-k]=magnitude;
        }
        fft(design,true);
        for(unsigned p=0;p<partitions;++p){work.fill({});
            for(unsigned j=0;j<block;++j){const unsigned n=p*block+j;if(n>=taps)break;
                const int offset=int(n)-int((taps-1)/2);
                // Average both halves to enforce symmetry even under roundoff.
                const unsigned a=(offset+int(designSize))%designSize,b=(designSize-a)%designSize;
                const double window=.5+.5*std::cos(2*pi*offset/(taps-1));
                work[j]=.5*(design[a].real()+design[b].real())*window;
            }
            fft(work,false);desired[p]=work;
        }
        if(!kernelReady||sr!=sampleRate)kernel=desired;
        previous=t;sampleRate=sr;kernelReady=true;return true;
    }
    void process(const Target& t,float* left,float* right,int frames,double sr,Path& diagnostics) {
        if(sampleRate!=sr)reset();
        if(!update(t,sr)){++diagnostics.invalidCoefficientSets;return;}
        if(!initialized){wet=t.bypass?0:1;initialized=true;}
        for(int i=0;i<frames;++i){
            wet+=std::clamp((t.bypass?0.:1.)-wet,-1./(.010*sr),1./(.010*sr));
            for(unsigned ch=0;ch<2;++ch){float* samples=ch?right:left;double x=samples?samples[i]:0;
                if(!std::isfinite(x)){x=0;++diagnostics.invalidSamples;}
                const double delayed=dry[ch][dryPosition];dry[ch][dryPosition]=x;input[ch][position]=x;
                const double y=delayed+wet*(output[ch][position]-delayed);
                if(samples){if(!std::isfinite(y)||std::abs(y)>std::numeric_limits<float>::max()){samples[i]=0;++diagnostics.invalidSamples;}else samples[i]=float(y);}
            }
            dryPosition=(dryPosition+1)%latency;
            if(++position!=block)continue;
            position=0;
            const double alpha=std::min(1.,block/(.020*sr));
            for(unsigned p=0;p<partitions;++p)for(unsigned k=0;k<fftSize;++k)kernel[p][k]+=alpha*(desired[p][k]-kernel[p][k]);
            for(unsigned ch=0;ch<2;++ch){
                work.fill({});for(unsigned j=0;j<block;++j)work[j]=input[ch][j];fft(work,false);history[ch][head]=work;
                work.fill({});for(unsigned p=0;p<partitions;++p){const auto& source=history[ch][(head+partitions-p)%partitions];
                    for(unsigned k=0;k<fftSize;++k)work[k]+=kernel[p][k]*source[k];}
                fft(work,true);for(unsigned j=0;j<block;++j){output[ch][j]=work[j].real()+overlap[ch][j];overlap[ch][j]=work[j+block].real();}
            }
            head=(head+1)%partitions;
        }
    }
};
}
