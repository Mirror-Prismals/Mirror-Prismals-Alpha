# Original Crowd model, from the supplied Egress prototype (UI/audio omitted).
import numpy as np
import math
from collections import deque
W,H=260.,154.;R=4.6;DOOR=6.65*R;CX,WALL=W/2,18.;LEFT,RIGHT=CX-DOOR/2,CX+DOOR/2;POST_R=.20*DOOR;TABLE=256;SCAN=LEFT+np.arange(TABLE)*(DOOR/TABLE)
class Crowd:
 def __init__(self,seed=19,count=100):
  self.rng=np.random.RandomState(seed);self.speed=1.;self.post_on=True;self.xy=(.56,.13);self.n=count;self.t=0.;self.exits=deque();self.total=0;self.p=np.empty((count,2))
  rows=[(x+(row%2)*R,WALL+3*R+row*2.12*R)for row in range(12)for x in np.arange(1.4*R,W-2*R,2.2*R)]
  self.p[4:]=np.asarray(rows)[self.rng.permutation(len(rows))[:count-4]];self.p[4:]+=self.rng.uniform(-1.2,1.2,(count-4,2));self.p[:4,0]=np.linspace(LEFT+2.2,RIGHT-2.2,4);self.p[:4,1]=WALL+np.array([4.1,8.35,8.35,4.1]);self.v=np.zeros_like(self.p);self.lane=self.rng.uniform(-1,1,count);self.phase=self.rng.uniform(0,2*np.pi,count);self.rate=self.rng.uniform(1.5,3.5,count);self.pace=self.rng.uniform(.85,1.15,count);self.i,self.j=np.triu_indices(count,1);self.pin=[];self.pin_home=self.pin_rest=None;self.hold=self.cooldown=0.;self.path=[];self.trace=np.zeros(TABLE);self.mask=np.zeros(TABLE,dtype=bool);self.wave=np.zeros(TABLE);self.measure()
 @property
 def post(self):
  u,v=self.xy;return(CX+(u-.5)*3.2*DOOR,WALL+POST_R+R*.35+v*2.6*DOOR)
 def contact_path(self):
  p=self.p;ids=np.flatnonzero((abs(p[:,0]-CX)<DOOR*.5+2.1*R)&(p[:,1]>WALL-.9*R)&(p[:,1]<WALL+5*R))
  if not len(ids):return[]
  a=p[ids];reach=1.25*R;starts=np.flatnonzero(np.hypot(np.maximum(0,a[:,0]-LEFT),a[:,1]-WALL)<=reach);ends=np.hypot(np.maximum(0,RIGHT-a[:,0]),a[:,1]-WALL)<=reach
  if not len(starts)or not np.any(ends):return[]
  delta=a[:,None,:]-a[None,:,:];linked=(delta**2).sum(axis=2)<=(2.18*R)**2;parent={int(s):-1 for s in starts};queue=deque(parent)
  while queue:
   k=queue.popleft()
   if ends[k]:
    chain=[]
    while k!=-1:chain.append(int(ids[k]));k=parent[k]
    return chain[::-1]
   for j in np.flatnonzero(linked[k]):
    if j not in parent:parent[j]=k;queue.append(j)
  return[]
 def walls(self):
  p=self.p;p[:,0]=np.clip(p[:,0],R,W-R);p[:,1]=np.minimum(p[:,1],H+R)
  for tip,left_side in ((LEFT,True),(RIGHT,False)):
   near_x=np.minimum(p[:,0],tip)if left_side else np.maximum(p[:,0],tip);near_y=np.minimum(p[:,1],WALL);dx,dy=p[:,0]-near_x,p[:,1]-near_y;d=np.hypot(dx,dy);inside=d<1.e-7
   if np.any(inside):
    toward_door=inside&(abs(p[:,0]-tip)<WALL-p[:,1]);p[toward_door,0]=tip+(R if left_side else -R);p[inside&~toward_door,1]=WALL+R
   k=np.maximum(0.,R-d)/np.maximum(d,1.e-7);p[:,0]+=dx*k;p[:,1]+=dy*k
  if self.post_on:
   px,py=self.post;dx,dy=p[:,0]-px,p[:,1]-py;d=np.hypot(dx,dy);dx[d<1.e-7]=1.;d[d<1.e-7]=1.;k=np.maximum(0,POST_R+R-d)/d;p[:,0]+=dx*k;p[:,1]+=dy*k
 def step(self,dt):
  self.t+=dt;p,v=self.p,self.v;old=p.copy();pace=22*self.speed;dx=CX+self.lane*(DOOR*.5-R)*.94-p[:,0];dy=np.minimum(-1.,WALL-p[:,1]-2*R);distance=np.hypot(dx,dy);vx=dx/distance;vy=dy/distance
  if self.post_on:
   px,py=self.post;ahead=(px-p[:,0])*vx+(py-p[:,1])*vy;lateral=(p[:,0]-px)*(-vy)+(p[:,1]-py)*vx;avoid=np.clip(1-abs(lateral)/(POST_R+1.7*R),0,1)*np.clip(1-ahead/(6*R),0,1)*(ahead>0);side=np.where(lateral>=0,1.,-1.);vx,vy=vx-vy*side*avoid*1.7,vy+vx*side*avoid*1.7
  vx+=.20*np.sin(self.phase+self.rate*self.t*(.4+self.speed));v[:,0]+=(vx*pace*self.pace-v[:,0])*min(1.,dt*7);v[:,1]+=(vy*pace*self.pace-v[:,1])*min(1.,dt*7);p[:]+=v*dt;close=(abs(p[self.i,0]-p[self.j,0])<R*2.9)&(abs(p[self.i,1]-p[self.j,1])<R*2.9);ia,ib=self.i[close],self.j[close]
  for _ in range(4):
   delta=p[ib]-p[ia];d=np.maximum(1.e-7,np.hypot(delta[:,0],delta[:,1]));push=np.maximum(0,2*R-d)*.46/d
   for axis in (0,1):
    corr=delta[:,axis]*push;p[:,axis]+=np.bincount(ib,weights=corr,minlength=self.n)-np.bincount(ia,weights=corr,minlength=self.n)
   if self.pin:p[self.pin]+=.56*(self.pin_home-p[self.pin])
   self.walls()
  v[:]=np.clip((p-old)/dt,-pace*2.5,pace*2.5);self.cooldown=max(0.,self.cooldown-dt)
  if self.pin:
   displacement=p[self.pin]-self.pin_home;span=np.clip((self.pin_rest[:,0]-LEFT)/DOOR,0,1);compliance=np.sin(np.pi*span)[:,None];self.pin_home+=dt*compliance*(22*displacement-2*(self.pin_home-self.pin_rest));load=float(np.max(np.hypot(displacement[:,0],displacement[:,1])))/R;self.hold-=dt*(.72+min(3.,7*load))
   if self.post_on:
    px,py=self.post
    if np.any(np.hypot(self.pin_home[:,0]-px,self.pin_home[:,1]-py)<POST_R+R):self.hold=0
   if self.hold<=0:
    k=min(self.pin,key=lambda j:abs(p[j,0]-CX));v[k,1]-=1.8*pace;self.pin=[];self.cooldown=self.rng.uniform(.35,1.05)
  for k in np.flatnonzero(p[:,1]<-R):
   self.total+=1;self.exits.append(self.t);p[k]=(self.rng.uniform(2*R,W-2*R),H+R);v[k]=0;self.lane[k]=self.rng.uniform(-1,1)
  while self.exits and self.exits[0]<self.t-3:self.exits.popleft()
 def measure(self):
  self.path=self.contact_path()if self.cooldown<=0 else[]
  if self.path and not self.pin and self.cooldown<=0:self.pin=list(self.path);self.pin_home=self.p[self.pin].copy();self.pin_rest=self.pin_home.copy();self.hold=self.rng.uniform(.42,1.5)*(.65+.4*self.speed)
  if self.path:
   points=np.vstack(([LEFT,WALL],self.p[self.path],[RIGHT,WALL]));y=np.full(TABLE,-np.inf)
   for a,b in zip(points[:-1],points[1:]):
    dx=b[0]-a[0]
    if abs(dx)<1.e-6:continue
    t=(SCAN-a[0])/dx;valid=(t>=-1.e-6)&(t<=1.000001);y[valid]=np.maximum(y[valid],a[1]+t[valid]*(b[1]-a[1]))
   mask=np.isfinite(y)
  else:
   near=self.p[(abs(self.p[:,0]-CX)<DOOR/2+R)&(self.p[:,1]>=WALL-.6*R)&(self.p[:,1]<=WALL+4.2*R)];y=np.full(TABLE,np.inf)
   for x0,y0 in near:
    dx=SCAN-x0;valid=abs(dx)<=R;edge=y0-np.sqrt(np.maximum(0,R*R-dx[valid]**2));y[valid]=np.minimum(y[valid],edge)
   mask=np.isfinite(y)
  self.trace,self.mask=np.where(mask,y,WALL),mask;raw=(WALL-self.trace)/(2.35*R);raw-=raw.mean();raw/=max(.46,float(np.max(abs(raw))));self.wave=raw
c=Crowd()
for step in range(121):
 if step in (0,2,30,60,120):print(','.join(map(str,[step,*c.p.ravel(),*c.wave])))
 c.step(1/60)
 if (step+1)%2==0:c.measure()
