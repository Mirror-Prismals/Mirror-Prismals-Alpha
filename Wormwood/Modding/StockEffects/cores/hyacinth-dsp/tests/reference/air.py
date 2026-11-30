# Original NumPy detector and signal equations from the supplied Airtrace.
import numpy as np, math
RATE=44100; FRAMES=512; BINS=96
p=dict(tune=.72,near=.53,pitch=9/28,sweep=.56,hold=.45,traffic=.47,level=.60,mode=0,burst=0)
class Receiver:
 def __init__(self,seed):
  self.rng=np.random.RandomState(seed);self.x=(np.arange(BINS)+.5)/BINS
  self.towers=np.array([self.bell(a,b) for a,b in ((.09,.013),(.21,.009),(.33,.015))]);self.wifi=np.array([self.bell(a,b) for a,b in ((.57,.036),(.76,.048),(.89,.029))])
  self.wifi_env=np.zeros(3);self.hop=.72;self.hop_env=0.;self.next_packet=0.;self.clock=0.;self.cursor=0.;self.trace=np.zeros(BINS);self.phrase_start=-10.;self.last_burst=0;self.pattern=(1.,.16,.55,.22,.86,.23,.62,.35);self.dt=FRAMES/RATE
  self.groups=np.array([self.bell(pos,.029) for pos in np.linspace(0,1,16)]);self.groups/=self.groups.sum(axis=1,keepdims=True)
  self.ratios=2**(np.array([12*(k//5)+(0,2,4,7,9)[k%5]for k in range(16)])/12.)
  pan=np.linspace(.18,.82,16)*(math.pi/2);self.pan=np.stack((np.cos(pan),np.sin(pan)));self.bank_phase=self.rng.uniform(0,2*np.pi,16);self.amp=np.zeros(16);self.phase=0.;self.phase_samples=np.arange(FRAMES)/RATE;self.ramp=(np.arange(FRAMES)+1.)/FRAMES;self.table_size=1024;self.table=np.zeros(1024);self.freq=110.;self.gain=0.;self.dc=np.zeros(2);pole=math.exp(-2*math.pi*9/RATE);self.dc_powers=pole**np.arange(1,FRAMES+1);self.dc_weights=(1-pole)/self.dc_powers;self.mode=0
 def bell(self,position,width):return np.exp(-.5*((self.x-position)/width)**2)
 def scan(self,p):
  dt=self.dt;self.clock+=dt
  if p['burst']!=self.last_burst:self.phrase_start=self.clock;self.next_packet=self.clock;self.last_burst=p['burst']
  age=self.clock-self.phrase_start;sending=age<2.;accent=self.pattern[int(age*8)%8]if sending else 0.;activity=p['traffic']
  self.wifi_env*=np.exp(-dt/(.055+.10*activity));self.hop_env*=math.exp(-dt/(.024+.028*activity))
  if self.clock>=self.next_packet:
   self.hop=self.rng.randint(0,40)/39.*.47+.50;self.hop_env=self.rng.uniform(.45,.9)+accent*.9;self.next_packet=self.clock+self.rng.uniform(.6,1.4)/(1.1+23.*activity**1.7+30.*accent)
  if self.rng.rand()<1-math.exp(-dt*(1.1+14*activity+38*accent)):
   band=self.rng.randint(3);self.wifi_env[band]=self.rng.uniform(.4,.95)+accent
  tower_amp=(.70,.48+.12*math.sin(self.clock*3.1),.44);towers=np.sum(self.towers*np.reshape(tower_amp,(3,1)),axis=0);packets=np.sum(self.wifi*self.wifi_env[:,None],axis=0)*.70+self.bell(self.hop,.010)*self.hop_env;near=p['near'];field=towers*(.18+.22*near)+packets*(.045+1.5*near**1.7);window=.08+.92*self.bell(p['tune'],.155);incoming=1-np.exp(-1.8*field*window)
  stop=self.cursor+dt*BINS*(1.5*20**p['sweep']);indices=np.arange(int(self.cursor),int(stop))%BINS;self.cursor=stop%BINS;self.trace*=math.exp(-dt/(.045*45**p['hold']));self.trace[indices]=np.maximum(self.trace[indices],incoming[indices])
 def trace_voice(self,phase,hz):
  spectrum=np.fft.rfft(self.trace);spectrum[0]=0.;spectrum[-1]*=.5;spectrum[1+int(.46*RATE/hz):]=0.;table=np.fft.irfft(spectrum,n=1024)*(1024/BINS);position=(phase%1.)*1024;index=position.astype(int);frac=position-index;nxt=(index+1)%1024;old=self.table[index]*(1-frac)+self.table[nxt]*frac;new=table[index]*(1-frac)+table[nxt]*frac;self.table=table;mono=(old+(new-old)*self.ramp)*2.9;return np.stack((mono,mono))
 def bank_voice(self,angles,amps,mode):
  real=np.cos(angles)*amps;imag=np.sin(angles)*amps if mode==2 else None;stereo=[]
  for weights in self.pan:
   re=np.sum(real*weights[:,None],axis=0)
   if mode==1:stereo.append(1.10*re)
   else:
    im=np.sum(imag*weights[:,None],axis=0);power=np.sum((amps*weights[:,None])**2,axis=0);stereo.append(2.25*(re*re+im*im-power))
  return np.array(stereo)
 def render(self,p):
  self.scan(p);target=440.*2**((36+int(round(28*p['pitch']))-69)/12.);end=self.freq+.55*(target-self.freq);t=self.phase_samples;cycles=t*(self.freq+.5*(end-self.freq)*t/self.dt);advance=self.dt*.5*(end+self.freq);phase=self.phase+cycles;mode=int(p['mode']);needed={mode,self.mode};voices={}
  if 0 in needed:voices[0]=self.trace_voice(phase,max(self.freq,end))
  if needed&{1,2}:
   angles=self.bank_phase[:,None]+2*np.pi*self.ratios[:,None]*cycles;new_amp=np.sqrt(np.sum(self.groups*self.trace**2,axis=1));amps=self.amp[:,None]+(new_amp-self.amp)[:,None]*self.ramp
   for kind in needed&{1,2}:voices[kind]=self.bank_voice(angles,amps,kind)
   self.amp=new_amp
  self.phase=(self.phase+advance)%1.;self.bank_phase=(self.bank_phase+2*np.pi*self.ratios*advance)%(2*np.pi);self.freq=end;wave=voices[mode]
  if mode!=self.mode:wave=voices[self.mode]*(1-self.ramp)+wave*self.ramp;self.mode=mode
  gain=p['level']**1.25*.78;limited=np.tanh(wave);baseline=self.dc_powers*(self.dc[:,None]+np.cumsum(limited*self.dc_weights,axis=1));self.dc=baseline[:,-1].copy();result=(limited-baseline)*(self.gain+(gain-self.gain)*self.ramp);self.gain=gain;return np.ascontiguousarray(np.clip(result,-.97,.97),dtype=np.float32)
r=Receiver(19)
for block in range(24):
 if block==8:p['burst']+=1
 if block==12:p['mode']=1
 if block==18:p['mode']=2
 data=r.render(p)
 if block in (0,7,8,12,18,23):
  print(','.join(map(str,[block,*r.trace,*data[:,[0,17,255,511]].ravel()])))
