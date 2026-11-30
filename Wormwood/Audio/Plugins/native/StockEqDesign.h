#pragma once
#include <algorithm>
#include <array>
#include <cmath>
#include <complex>
#include <limits>

// Minimum-phase spectral factor of a rationally matched Butterworth shelf.
// This retains the analog U-shaping magnitude at finite Nyquist, rather than
// mapping analog infinity to Nyquist as the original bilinear shelves do.
// The fixed positive rational map was fitted offline; no iterative curve fitting, allocation,
// oversampling, buffering delay, or dependency is used during processing.
namespace StockEqDesign {
constexpr long double pi = 3.141592653589793238462643383279502884L;
struct Coeff { double b0=1,b1=0,b2=0,a1=0,a2=0; };
using Curve = std::array<Coeff,16>;
using C = std::complex<long double>;
// A positive monotone rational approximation to (2 asin(sqrt(x))/pi)^2,
// x=sin^2(pi f/Fs). Written in u=1-x for conditioning at Nyquist.
constexpr std::array<long double,4> reducedNumerator{{2.06404588997e-6L,.00362820893866311L,.13405127361931496L,.26760318796548319L}};
constexpr std::array<long double,5> numerator{{reducedNumerator[0],reducedNumerator[1]-reducedNumerator[0],reducedNumerator[2]-reducedNumerator[1],reducedNumerator[3]-reducedNumerator[2],-reducedNumerator[3]}};
constexpr std::array<long double,5> denominator{{2.06404588997e-6L,.00384576612741312L,.17555522752719882L,.6477942478063781L,.17280269449311997L}};
inline long double evaluate(const std::array<long double,5>& p,long double u) {
    long double y=p[4];for(int k=3;k>=0;--k)y=y*u+p[k];return y;
}
inline bool laguerre(const std::array<C,5>& a,int n,C& x) {
    for(int iteration=0;iteration<80;++iteration) {
        C b=a[n],d=0,f=0;
        long double error=std::abs(b),ax=std::abs(x);
        for(int k=n-1;k>=0;--k){f=x*f+d;d=x*d+b;b=x*b+a[k];error=std::abs(b)+ax*error;}
        if(std::abs(b)<=32*std::numeric_limits<long double>::epsilon()*error)return true;
        const C g=d/b,h=g*g-2.0L*f/b;
        const C root=std::sqrt(static_cast<long double>(n-1)*(static_cast<long double>(n)*h-g*g));
        const C gp=g+root,gm=g-root,div=std::abs(gp)>std::abs(gm)?gp:gm;
        const C step=std::abs(div)>0?static_cast<long double>(n)/div:std::polar(1+ax,static_cast<long double>(iteration));
        const C next=x-step;
        if(next==x)return true;
        x=next;
    }
    return false;
}
inline bool quarticRoots(const std::array<C,5>& a,std::array<C,4>& roots) {
    auto deflated=a;
    for(int n=4;n>0;--n) {
        C root=0;
        if(!laguerre(deflated,n,root))return false;
        roots[n-1]=root;
        C b=deflated[n];
        for(int k=n-1;k>=0;--k){C old=deflated[k];deflated[k]=b;b=root*b+old;}
    }
    for(auto& root:roots)if(!laguerre(a,4,root))return false;
    return true;
}
struct Pair { C a,b; };
inline bool pairs(long double radius,int order,std::array<Pair,16>& out) {
    std::array<C,32> roots{};
    int count=0;
    // The rational map has real coefficients: conjugate Butterworth roots
    // produce conjugate digital roots. Solve each pair only once. Besides
    // reducing design work, this keeps conjugacy exact before real SOS pairing.
    for(int k=0;k<(order+1)/2;++k) {
        C y=std::polar(radius,pi*(2*k+1)/order);
        if(2*k+1==order)y=C(-radius,0);
        std::array<C,5> poly{};
        for(int j=0;j<5;++j)poly[j]=numerator[j]-y*denominator[j];
        // A vanishing leading term represents a root at infinity, which maps
        // to z=0. Solve in 1/u when better conditioned, including that limit.
        const bool inverse=std::abs(poly[4])<std::abs(poly[0]);
        if(inverse)std::reverse(poly.begin(),poly.end());
        std::array<C,4> u{};
        if(!quarticRoots(poly,u))return false;
        for(const C v:u) {
            C z;
            if(inverse) {
                const C a=2.0L-v,b=2.0L*std::sqrt(1.0L-v);
                const C plus=a+b,minus=a-b;
                z=v/(std::abs(plus)>std::abs(minus)?plus:minus);
            } else {
                const C middle=2.0L*v-1.0L,delta=2.0L*std::sqrt(v*(v-1.0L));
                const C plus=middle+delta,minus=middle-delta;
                z=std::abs(plus)>std::abs(minus)?1.0L/plus:1.0L/minus;
            }
            if(!std::isfinite(std::abs(z))||std::abs(z)>=1)return false;
            roots[count++]=z;
            if(2*k+1<order)roots[count++]=std::conj(z);
        }
    }
    // Pair real roots in their fixed left-to-right order. Never group them in
    // the arbitrary order returned by the polynomial solver.
    std::sort(roots.begin(),roots.begin()+count,[](C a,C b){
        const bool ar=std::abs(a.imag())<1e-12L,br=std::abs(b.imag())<1e-12L;
        if(ar!=br)return ar;
        return a.real()<b.real();
    });
    std::array<bool,32> used{};
    int n=0;
    for(int i=0;i<count;++i) {
        if(used[i])continue;
        int best=-1;long double distance=std::numeric_limits<long double>::max();
        const bool real=std::abs(roots[i].imag())<1e-12L;
        for(int j=i+1;j<count;++j) {
            if(used[j])continue;
            if(real && std::abs(roots[j].imag())>=1e-12L)continue;
            const long double d=real?static_cast<long double>(j):std::abs(roots[j]-std::conj(roots[i]));
            if(d<distance){best=j;distance=d;}
        }
        if(best<0||(!real&&distance>1e-8L))return false;
        used[i]=used[best]=true;
        if(real)out[n++]={C(roots[i].real(),0),C(roots[best].real(),0)};
        else {const C z=(roots[i]+std::conj(roots[best]))*.5L;out[n++]={z,std::conj(z)};}
    }
    std::sort(out.begin(),out.begin()+n,[](const Pair& a,const Pair& b){return (a.a+a.b).real()<(b.a+b.b).real();});
    return n==2*order;
}
inline bool edge(Curve& out,double hz,double db,int order,double sr) {
    const long double x=std::pow(std::sin(pi*hz/sr),2),u=1-x;
    long double r=reducedNumerator[3];
    for(int j=2;j>=0;--j)r=r*u+reducedNumerator[j];
    const long double center=x*r/evaluate(denominator,u);
    const long double ratio=std::pow(10.0L,static_cast<long double>(db)/(20*order));
    std::array<Pair,16> zeros{},poles{};
    if(!pairs(center/ratio,order,zeros))return false;
    if(ratio==1.0L)poles=zeros; // neutral banks have exactly cancelling roots
    else if(!pairs(center*ratio,order,poles))return false;
    out={};
    for(int i=0;i<2*order;++i) {
        const auto z=zeros[i],p=poles[i];
        const long double g=(((1.0L-p.a)*(1.0L-p.b))/((1.0L-z.a)*(1.0L-z.b))).real();
        out[i]={double(g),double(-g*(z.a+z.b).real()),double(g*(z.a*z.b).real()),double(-(p.a+p.b).real()),double((p.a*p.b).real())};
    }
    return true;
}
}
