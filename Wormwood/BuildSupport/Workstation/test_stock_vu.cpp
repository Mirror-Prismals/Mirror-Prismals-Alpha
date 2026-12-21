#include <cassert>
#include <vector>
#include <cstring>
#include "StockVuMeter.h"
int main(){
 for(double rate:{44100.,48000.,96000.}){
  StockVuMeter m;std::vector<float> l(512),r(512),ol(512),orr(512);
  for(int i=0;i<512;i++){l[i]=std::sin(i*.14)*.18f;r[i]=std::cos(i*.09)*.08f;}
  for(int j=0;j<100;j++)m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  assert(!std::memcmp(l.data(),ol.data(),512*sizeof(float)));assert(!std::memcmp(r.data(),orr.data(),512*sizeof(float)));
  assert(std::isfinite(m.dbfs())&&m.dbfs()>-35.&&m.dbfs()<-15.);
  m.bypassed.store(true);auto s=m.state();m.reset();m.restore(s);assert(m.bypassed.load());
  m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);assert(m.dbfs()<=-100.);
  assert(!std::memcmp(l.data(),ol.data(),512*sizeof(float)));
  m.bypassed.store(false);std::fill(l.begin(),l.end(),float(std::pow(10.,-18./20.)));r=l;
  for(int j=0;j<500;j++)m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  assert(std::abs(m.dbfs()+18.)<.001);
  // Stereo 1 kHz tone at -20 dBFS peak. Block size is intentionally
  // unrelated to either the meter window or the tone's period.
  m.requestReset();
  nlohmann::json reading;
  for(int block=0;block*512<rate*2.;++block){
   for(int i=0;i<512;++i)l[i]=r[i]=.1f*float(std::sin((block*512+i)*(2.*3.141592653589793*1000./rate)));
   m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  }
  m.addReadings(reading);
  assert(std::abs(reading["momentary_lufs"].get<double>()+20.)<.15);
  assert(std::abs(reading["integrated_lufs"].get<double>()+20.)<.15);
  assert(std::abs(reading["true_peak_dbtp"].get<double>()+20.)<.02);
  assert(!reading["clipped"].get<bool>());
  // Add five seconds at a much lower level. The integrated reading
  // should exclude quiet windows via its relative loudness gate.
  for(int block=0;block*512<rate*5.;++block){
   for(int i=0;i<512;++i)l[i]=r[i]=.001f*float(std::sin((block*512+i)*(2.*3.141592653589793*1000./rate)));
   m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  }
  m.addReadings(reading);
  assert(std::abs(reading["momentary_lufs"].get<double>()+60.)<.15);
  assert(std::abs(reading["integrated_lufs"].get<double>()+20.)<.5);
  // Quarter-rate sine, phase shifted so both sample peaks are below FS.
  // Ramp its envelope to exclude the transient from the held true peak.
  m.requestReset();
  for(int i=0;i<512;++i){l[i]=0.f;r[i]=(i%4<2?.8f:-.8f)*std::min(1.f,i/256.f);}
  m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  m.addReadings(reading);
  assert(reading["clipped"].get<bool>());
  assert(std::abs(reading["true_peak_dbtp"].get<double>()-1.072)<.03);
  std::fill(r.begin(),r.end(),0.f);
  m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  m.addReadings(reading);assert(reading["clipped"].get<bool>());
  m.requestReset();
  m.addReadings(reading);assert(reading["clipped"]==false&&reading["true_peak_dbtp"]==-120.);
  m.process(l.data(),r.data(),ol.data(),orr.data(),512,rate);
  m.addReadings(reading);
  assert(reading["clipped"]==false&&reading["integrated_lufs"]==-120.);
  assert(!m.state().contains("integrated_lufs"));
 }
}
