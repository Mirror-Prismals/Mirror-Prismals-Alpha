// Wormwood U-shaping DSP. Session parameters and public controls retain the
// original Cardinal format; the matched minimum-phase engine is independent.
#include "StockEq.h"
using json = nlohmann::json;
#include <algorithm>
#include <cmath>
#include <complex>

namespace LShapingSystemLogic {
namespace {
constexpr double kPi = 3.14159265358979323846;
constexpr std::array<int, 7> kSlopes{{6, 12, 18, 24, 30, 36, 48}};
float finiteClamp(float value, float low, float high, float fallback) {
    return std::clamp(std::isfinite(value) ? value : fallback, low, high);
}
int orderFor(int slope) {
    int nearest = 12;
    for (int option : kSlopes)
        if (std::abs(double(slope) - option) < std::abs(double(slope) - nearest)) nearest = option;
    return nearest / 6;
}
std::array<double, 2> frequencies(const LShapingTrackState& s, float sr) {
    const float upper = std::min(20000.0f, sr * 0.475f);
    double low = finiteClamp(s.bands[0].frequencyHz.load(std::memory_order_relaxed), 20, upper / 1.01f, 180);
    double high = finiteClamp(s.bands[1].frequencyHz.load(std::memory_order_relaxed), float(low * 1.01), upper, 6000);
    return {{low, high}};
}
StockEqDsp::Target targetFor(const LShapingTrackState& s,float sr) {
    const auto hz=frequencies(s,sr);
    StockEqDsp::Target t;
    for(int e=0;e<2;++e) {
        t.logHz[e]=std::log(hz[e]);
        const int order=orderFor(s.bands[e].slopeDbOct.load(std::memory_order_relaxed));
        t.orderIndex[e]=unsigned(std::find(std::begin(StockEqDsp::kOrders),std::end(StockEqDsp::kOrders),unsigned(order))-std::begin(StockEqDsp::kOrders));
    }
    t.gainDb=finiteClamp(s.gainDb.load(std::memory_order_relaxed),-24,24,0);
    t.bypass=s.bypassed.load(std::memory_order_relaxed);
    return t;
}
LShapingDspPathState& pathFor(LShapingTrackState& s,ProcessingPath path) {
    return path==ProcessingPath::Offline?s.offline:s.realtime;
}
void process(LShapingTrackState& s,float* l,float* r,int frames,float sr,ProcessingPath path) {
    if(!l||frames<=0||!std::isfinite(sr)||sr<100)return;
    if(s.linearPhase.load(std::memory_order_relaxed)) {
        auto& linear=path==ProcessingPath::Offline?s.linearOffline:s.linearRealtime;
        if(!linear){++pathFor(s,path).invalidCoefficientSets;return;}
        linear->process(targetFor(s,sr),l,r,frames,sr,pathFor(s,path));
    } else StockEqDsp::process(pathFor(s,path),targetFor(s,sr),l,r,frames,sr);
}
float readNumber(const json& value, const char* key, float fallback) {
    auto it = value.find(key);
    if (it == value.end() || !it->is_number()) return fallback;
    const float result = it->get<float>();
    return std::isfinite(result) ? result : fallback;
}
} // namespace

void PrepareLinear(LShapingTrackState& s) {
    if(!s.linearRealtime)s.linearRealtime=std::make_unique<StockEqDsp::LinearPath>();
    if(!s.linearOffline)s.linearOffline=std::make_unique<StockEqDsp::LinearPath>();
}
void ResetPath(LShapingTrackState& s, ProcessingPath p) {
    pathFor(s, p) = {};
    auto& linear=p==ProcessingPath::Offline?s.linearOffline:s.linearRealtime;
    if(linear)linear->reset();
}
void ProcessStereo(LShapingTrackState& s, float* l, float* r, int n, float sr, ProcessingPath p) {
    if (r) process(s, l, r, n, sr, p);
}
void ProcessMono(LShapingTrackState& s, float* x, int n, float sr, ProcessingPath p) { process(s, x, nullptr, n, sr, p); }
void ResponseCurveDb(const LShapingTrackState& s, const float* hz, float* result, int count, float sr) {
    if (!hz || !result || count <= 0) return;
    if (s.bypassed.load(std::memory_order_relaxed) || !std::isfinite(sr) || sr < 100) {
        std::fill(result, result + count, 0.0f); return;
    }
    const auto hzEdges=frequencies(s,sr);
    const double gain=finiteClamp(s.gainDb.load(std::memory_order_relaxed),-24,24,0);
    std::array<StockEqDesign::Curve,2> c{};
    for(int e=0;e<2;++e) {
        if(!StockEqDesign::edge(c[e],hzEdges[e],e==0?gain:-gain,
            orderFor(s.bands[e].slopeDbOct.load(std::memory_order_relaxed)),sr)) {
            std::fill(result,result+count,0.f);return;
        }
    }
    for(int i=0;i<count;++i) {
        const double w=2*kPi*finiteClamp(hz[i],0,sr*.5f,1000)/sr;
        const auto z=std::polar(1.0,-w);double db=0;
        for(const auto& edge:c)for(const auto& a:edge) {
            const auto h=(a.b0+a.b1*z+a.b2*z*z)/(1.0+a.a1*z+a.a2*z*z);
            db+=20*std::log10(std::max(1e-12,std::abs(h)));
        }
        result[i]=float(std::clamp(db,-48.0,48.0));
    }
}
float ResponseDb(const LShapingTrackState& s, float hz, float sr) {
    float result = 0;
    ResponseCurveDb(s, &hz, &result, 1, sr);
    return result;
}

json Serialize(const LShapingTrackState& s) {
    const auto hz = frequencies(s, 48000);
    json out = {{"version", 2}, {"bypassed", s.bypassed.load(std::memory_order_relaxed)},
                {"linear_phase", s.linearPhase.load(std::memory_order_relaxed)},
                {"gain_db", finiteClamp(s.gainDb.load(std::memory_order_relaxed), -24, 24, 0)}, {"edges", json::array()}};
    for (int i = 0; i < 2; ++i) out["edges"].push_back({{"frequency_hz", hz[i]},
        {"slope_db_oct", 6*orderFor(s.bands[i].slopeDbOct.load(std::memory_order_relaxed))}});
    return out;
}
void Deserialize(LShapingTrackState& s, const json& v) {
    if (!v.is_object()) return;
    s.linearPhase.store(v.contains("linear_phase") && v["linear_phase"].is_boolean() && v["linear_phase"].get<bool>());
    if(s.linearPhase.load())PrepareLinear(s);
    s.bypassed.store(v.contains("bypassed") && v["bypassed"].is_boolean() && v["bypassed"].get<bool>(), std::memory_order_relaxed);
    // Old independent shelf gains have no unique single-band equivalent.
    // Keep their transition positions but reset the replacement band to unity.
    const bool modern = v.contains("edges") && v["edges"].is_array();
    s.gainDb.store(modern ? finiteClamp(readNumber(v, "gain_db", 0), -24, 24, 0) : 0, std::memory_order_relaxed);
    auto edges = v.find(modern ? "edges" : "poles");
    for (int i = 0; i < 2; ++i) {
        const json e = edges != v.end() && edges->is_array() && i < int(edges->size()) && (*edges)[i].is_object() ? (*edges)[i] : json::object();
        s.bands[i].frequencyHz.store(finiteClamp(readNumber(e, "frequency_hz", i ? 6000 : 180), 20, 20000, i ? 6000 : 180), std::memory_order_relaxed);
        s.bands[i].slopeDbOct.store(6*orderFor(int(finiteClamp(readNumber(e, "slope_db_oct", 12), 6, 48, 12))), std::memory_order_relaxed);
    }
    const auto hz = frequencies(s, 48000);
    for (int i = 0; i < 2; ++i) s.bands[i].frequencyHz.store(float(hz[i]), std::memory_order_relaxed);
    ResetPath(s, ProcessingPath::Realtime); ResetPath(s, ProcessingPath::Offline);
}

} // namespace LShapingSystemLogic
