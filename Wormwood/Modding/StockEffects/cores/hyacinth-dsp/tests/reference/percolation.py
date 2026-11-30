"""Independent NumPy reference, transcribed from the supplied Pythonista DSP.
Run to regenerate percolation.json. No native audio/UI imports are needed.
"""
import numpy as np
import math,json
from pathlib import Path
class Reference:
 def __init__(self,sr,p):
  self.sr=sr;self.p=p;self.seed=9;self.serial=0;self.voices=[];self.fixed=self.cycle(np.random.RandomState(9));self.history=np.zeros(46);self.dc=0.;self.volume=.65
  t=np.arange(47,dtype=np.float64)-23.;taps=.45*np.sinc(.45*t)*np.hamming(47);self.fir=taps/taps.sum()
 def cycle(self,rng):
  p=self.p;probs=np.clip(p[1]+np.linspace(p[2],-p[2],32),0.,1.);occupation=rng.random_sample((32,24))<probs[:,None]
  bits=int.from_bytes(np.packbits(occupation,axis=1)[::-1].tobytes(),'big');full=(1<<768)-1;left=sum(1<<(r*24+23) for r in range(32));right=sum(1<<(r*24) for r in range(32));front=bits&0xffffff;visited=front;fronts=[];burned=[];rows=[];words=[]
  while front:
   row=(front.bit_length()-1)//24;fronts.append(front);burned.append(visited);rows.append(row);words.append((front>>(24*row))&0xffffff)
   neighbours=(front<<24)|(front>>24)|((front&(full^left))<<1)|((front&(full^right))>>1);front=neighbours&bits&~visited;visited|=front
  if not words:fronts=[0];burned=[0];rows=[-1];words=[0]
  w=np.asarray(words,dtype=np.uint32);values=np.array([w.astype(np.float64)*2./16777215.-1.,((w>>16)&255)*2./255.-1.,((w>>8)&255)*2./255.-1.,(w&255)*2./255.-1.])
  return dict(bits=bits,fronts=fronts,burned=burned,rows=rows,words=words,values=values)
 def note(self,n,vel):
  self.serial+=1;rng=np.random.RandomState((9+104729*(self.serial-1))&0xffffffff);cycle=self.cycle(rng) if self.p[3] else self.fixed;self.voices.append(dict(n=n,vel=vel,rng=rng,c=cycle,phase=0.,completed=0,level=0.))
 def render(self,frames):
  high=np.zeros(frames*2);p=self.p
  for v in self.voices:
   freq=min(.45*self.sr,2000. if p[3] else float('inf'),max(.01,p[0]*2**((v['n']-48+p[7])/12.)));step=freq/(self.sr*2);pos=0;out=np.empty(frames*2)
   while pos<len(out):
    if not p[3] and v['c'] is self.fixed:
     count=len(out)-pos;absolute=v['phase']+step*np.arange(count,dtype=np.float64);loc=(absolute%1.)*len(v['c']['words']);indices=np.minimum(loc.astype(np.int64),len(v['c']['words'])-1);fraction=(loc-indices)*p[5];values=v['c']['values'][int(p[4])];a=values[indices];b=values[np.minimum(indices+1,len(values)-1)];out[pos:]=a+(b-a)*fraction
     phase=v['phase']+step*count;completed=int(math.floor(phase+1e-11));v['completed']+=completed;v['phase']=max(0.,phase-completed);pos=len(out);continue
    count=max(1,int(math.ceil((1.-v['phase'])/step-1e-11)));count=min(len(out)-pos,count)
    phase=v['phase']+step*np.arange(count,dtype=np.float64);loc=np.minimum(phase,1.-1e-14)*len(v['c']['words']);indices=np.minimum(loc.astype(np.int64),len(v['c']['words'])-1);frac=(loc-indices)*p[5];values=v['c']['values'][int(p[4])];a=values[indices];b=values[np.minimum(indices+1,len(values)-1)];out[pos:pos+count]=a+(b-a)*frac
    v['phase']+=step*count;pos+=count
    if v['phase']>=1.-1e-11:v['phase']=max(0.,v['phase']-1.);v['completed']+=1;v['c']=self.cycle(v['rng']) if p[3] else self.fixed
   t=np.arange(frames*2)/(self.sr*2);envelope=v['vel']+(v['level']-v['vel'])*np.exp(-t/.004);v['level']=v['vel']+(v['level']-v['vel'])*math.exp(-(frames*2/(self.sr*2))/.004);high+=out*envelope
  combined=np.concatenate((self.history,high));filtered=np.convolve(combined,self.fir,'valid');self.history=combined[-46:].copy();out=filtered[::2]
  alpha=math.exp(-2*math.pi*5/self.sr);powers=alpha**np.arange(1,frames+1);low=powers*(self.dc+np.cumsum((1-alpha)*out/powers));self.dc=float(low[-1]);out-=low;t=np.arange(frames)/self.sr;volume=p[6]+(self.volume-p[6])*np.exp(-t/.015);self.volume=p[6]+(self.volume-p[6])*math.exp(-(frames/self.sr)/.015)
  return (np.clip(out/3.,-.98,.98)*volume).astype(np.float32)
if __name__=='__main__':
 result={'cycles':[],'audio':[]}
 for seed,density,gradient in [(9,.6,.4),(13,.7,.1),(0,0.,0.),(4294967295,1.,0.)]:
  ref=Reference(44100,[130.8127826503,density,gradient,1,0,.15,.45,0]);c=ref.cycle(np.random.RandomState(seed));result['cycles'].append(dict(seed=seed,density=density,gradient=gradient,occupied=[(c['bits']>>(r*24))&0xffffff for r in range(32)],words=c['words'],rows=c['rows'],fronts=[[(f>>(r*24))&0xffffff for r in range(32)]for f in c['fronts']]))
 for sr,rate,fresh,channel,smooth,notes in [(44100,130.8127826503,0,0,.15,[48]),(48000,128.,1,0,1.,[48]),(44100,32.,1,1,0.,[48,55,60]),(48000,512.,0,2,.6,[48,52,59]),(48000,2.,1,3,.15,[48]),(48000,2000.,1,0,.15,[72])]:
  p=[rate,.6,.4,fresh,channel,smooth,.45,0];ref=Reference(sr,p)
  for n in notes:ref.note(n,.8)
  audio=np.concatenate([ref.render(256) for _ in range(12)])
  result['audio'].append(dict(sr=sr,params=p,notes=notes,samples=audio.tolist()))
 Path(__file__).with_name('percolation.json').write_text(json.dumps(result,separators=(',',':'))+'\n')
