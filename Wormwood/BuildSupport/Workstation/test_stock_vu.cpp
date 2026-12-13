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
 }
}
