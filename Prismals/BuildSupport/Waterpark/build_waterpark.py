"""Blender master, GLB, render/collision asset and shared ride centerlines (metres)."""
import bpy, math, json, os
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2]
ART=ROOT/'Art/Waterpark'; ASSET=ROOT/'Assets/Procedures/Assets/Waterpark'
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
def mat(name,c,rough=.4,metal=0):
 m=bpy.data.materials.new(name);m.diffuse_color=(*c,1);m.use_nodes=True
 bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*c,1);bs.inputs['Roughness'].default_value=rough;bs.inputs['Metallic'].default_value=metal
 return m
magenta=mat('Magenta gelcoat fiberglass',(.85,.014,.34),.2)
lime=mat('Lime gelcoat fiberglass',(.48,.93,.025),.2)
stone=mat('Warm limestone paving',(.62,.58,.48),.82)
steel=mat('Brushed galvanized steel',(.44,.52,.56),.3,.72)
rock=mat('Cavern weathered limestone',(.32,.29,.24),.92)
hill=mat('Landscaped grass hill',(.18,.27,.075),.94)
white=mat('Ivory signs',(.92,.89,.73),.5)
dark=mat('Graphite lettering',(.026,.05,.06),.6)
aqua=mat('Pool ceramic turquoise',(.06,.44,.48),.32)
blue=mat('Depths blue limestone',(.065,.13,.24),.86)
timber=mat('Mine timber',(.20,.095,.035),.85)
water_features=[];excavation=[];caverns=[]
objects=[]
def mark(o,m,collision=True):
 o.data.materials.append(m);o['collision']=collision;objects.append(o);return o
def mesh(name,verts,faces,m,collision=True):
 d=bpy.data.meshes.new(name);d.from_pydata(verts,[],faces);d.update();o=bpy.data.objects.new(name,d);bpy.context.collection.objects.link(o);return mark(o,m,collision)
def box(name,p,size,m,collision=True):
 verts=[tuple(p[k]+size[k]*q[k]*.5 for k in range(3)) for q in [(-1,-1,-1),(1,-1,-1),(1,1,-1),(-1,1,-1),(-1,-1,1),(1,-1,1),(1,1,1),(-1,1,1)]]
 return mesh(name,verts,[(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)],m,collision)
def rod(name,a,b,r=.05,m=steel,collision=False):
 a,b=Vector(a),Vector(b);axis=(b-a).normalized();u=axis.cross(Vector((0,0,1)) if abs(axis.z)<.9 else Vector((1,0,0))).normalized();v=axis.cross(u)
 verts=[tuple(p+r*(u*math.cos(j*math.tau/6)+v*math.sin(j*math.tau/6))) for p in [a,b] for j in range(6)]
 faces=[tuple(reversed(range(6))),tuple(range(6,12))]+[(j,(j+1)%6,(j+1)%6+6,j+6) for j in range(6)]
 return mesh(name,verts,faces,m,collision)
# Coordinates are engine x/y/z; convert to Blender x/-z/y at export/input boundaries.
def B(p):return (p[0],-p[2],p[1])
def cube(name,p,s,m,collision=True):
 # Surface slabs must have real openings where the flumes pass underground.
 # Otherwise their flat concrete collision bisects an otherwise closed tube.
 if collision and s[1]<=1 and abs(p[1])<1:
  rects=[(p[0]-s[0]/2,p[0]+s[0]/2,p[2]-s[2]/2,p[2]+s[2]/2)]
  for hx0,hx1,hz0,hz1 in [(-21,-4,-19,8),(4,21,-19,8)]:
   parts=[]
   for x0,x1,z0,z1 in rects:
    a,b=max(x0,hx0),min(x1,hx1);c,d=max(z0,hz0),min(z1,hz1)
    if a>=b or c>=d:parts.append((x0,x1,z0,z1));continue
    for rect in [(x0,a,z0,z1),(b,x1,z0,z1),(a,b,z0,c),(a,b,d,z1)]:
     if rect[1]-rect[0]>.001 and rect[3]-rect[2]>.001:parts.append(rect)
   rects=parts
  result=None
  for x0,x1,z0,z1 in rects:result=box(name,B([(x0+x1)/2,p[1],(z0+z1)/2]),(x1-x0,z1-z0,s[1]),m,collision)
  return result
 return box(name,B(p),(s[0],s[2],s[1]),m,collision)
def beam(name,a,b,r=.05,m=steel,collision=False):return rod(name,B(a),B(b),r,m,collision)
def surface(name,verts,faces,m,collision=True):return mesh(name,[B(p) for p in verts],faces,m,collision)
def sign(text,p,size=1,m=white):
 bpy.ops.object.text_add(location=B(p),rotation=(math.pi/2,0,0));o=bpy.context.object;o.name=text;o.data.body=text;o.data.align_x='CENTER';o.data.size=size;o.data.extrude=0;o.data.resolution_u=2;o.data.materials.append(m);o['collision']=False
 bpy.ops.object.convert(target='MESH');objects.append(bpy.context.object)
def stairs(name,x,z,y0,y1,width=3,run=1):
 n=math.ceil(abs(y1-y0)/.18);depth=abs(y1-y0)*1.8/n
 for i in range(n):
  h=y0+(y1-y0)*(i+1)/n
  cube(name+' tread', [x,h-.09,z+run*(i+.5)*depth],[width,.18,depth+.015],stone)
 for side in [-1,1]:
  xx=x+side*(width/2-.12)
  for i in range(0,n+1,6):
   y=y0+(y1-y0)*i/n;zz=z+run*i*depth;beam(name+' baluster',[xx,y,zz],[xx,y+1.05,zz],.035,collision=True)
  beam(name+' handrail',[xx,y0+1.05,z],[xx,y1+1.05,z+run*n*depth],.045,collision=True)
 return z+run*n*depth
# Spacious raised park, with a real void beneath its landscaped eastern hill.
cube('Splash garden base',[-28,-.25,4],[54,.5,62],aqua)
cube('Outdoor west promenade',[-44,-.25,-45],[14,.5,36],stone)
cube('Outdoor east promenade',[-6,-.25,-45],[10,.5,36],stone)
cube('Outdoor pool north coping',[-24,-.25,-31],[26,.5,8],stone)
cube('Northern plaza',[24,-.25,23],[50,.5,40],stone)
cube('Eastern return promenade',[53,-.25,-34],[2,.5,72],stone)
cube('Mine daylight bridge',[51,-.12,-27.5],[7,.24,3],stone)
cube('South pool coping',[-25,-.25,-67],[54,.5,8],stone)
# Outdoor basin: walls and bed, no opaque cap over water.
cube('Magenta pool bed',[-24,-2.25,-49],[24,.4,28],aqua)
for x in [-36.3,-11.7]:cube('Outdoor basin side',[x,-1.1,-49],[.6,2.16,28],stone)
for z in [-63.3,-34.7]:cube('Outdoor basin end',[-24,-1.1,z],[25,2.16,.6],stone)
stairs('Outdoor pool exit',-33,-38.7,-2.05,0,2.4,1)
# Tower at the two adjacent launch mouths. Stair flights turn on landings.
cube('Shared launch deck',[0,50.4,24],[16,.4,11],stone)
for x in [-7,7]:
 for z in [19,29]:beam('Tower column',[x,0,z],[x,50.5,z],.2,collision=True)
for level in range(12):
 y=level*4.2
 # 4.08m rise, 7.344m run, alternating direction.
 zz=18 if level%2==0 else 25.56
 xx=-13 if level%2==0 else -17
 end=stairs('Tower flight %02d'%level,xx,zz,y,y+4.2,3,1 if level%2==0 else -1)
 cube('Tower landing',[-15,y+4.2-.115,end+(1.5 if level%2==0 else -1.5)],[8,.24,3],stone)
 for x in [xx-1.4,xx+1.4]:beam('Tower diagonal',[x,y,zz],[x,y+4.2,end],.08)
cube('Top stair bridge',[-11,50.49,18.25],[9,.24,3.5],stone)
for x in [-19,-11]:
 for z in [15,28.344]:beam('Stair tower column',[x,0,z],[x,50.48,z],.15,collision=True)
for z in [29]:beam('Deck rear rail',[-7,51.6,z],[7,51.6,z],.05,collision=True)
# Cardinal-inspired S curves; editable control points feed Blender and gameplay.
paths=[]
for name,m,side in [('MAGENTA',magenta,-1),('LIME',lime,1)]:
 control=[[side*4,52,19],[side*4,51.8,13],[side*18,50,5],[side*34,49,-3],[side*37,48,-10]]
 # Two broad aerial corkscrews; separate vertical bands prevent crossings.
 for j in range(1,25):
  t=j/24;angle=math.pi+t*math.tau*1.5
  control.append([side*(24-13*math.cos(angle)),48-48*t, -10+15*math.sin(angle)])
 # Two subterranean spirals, then a straight splashdown into the grotto.
 for j in range(1,29):
  t=j/28;angle=math.pi+math.tau*1.5+t*math.tau*2.5
  control.append([side*(24-13*math.cos(angle)), -82*t,-10+15*math.sin(angle)-22*t])
 control += [[side*35,-85,-42],[side*23,-86.5,-49],[side*23,-86.5,-55]]
 paths.append((name,m,control))
def samples(points):
 pts=[Vector(p) for p in points];out=[]
 for i in range(len(pts)-1):
  a=pts[max(0,i-1)];b=pts[i];c=pts[i+1];d=pts[min(len(pts)-1,i+2)]
  n=max(3,math.ceil((c-b).length*.45))
  for j in range(n):
   t=j/n;out.append(.5*((2*b)+(-a+c)*t+(2*a-5*b+4*c-d)*t*t+(-a+3*b-3*c+d)*t*t*t))
 out.append(pts[-1])
 # Monotone drop avoids spline-created uphill lips at launch and discharge.
 for i in range(1,len(out)):out[i].y=max(pts[-1].y,min(out[i].y,out[i-1].y))
 return out
rides=[]
for name,m,control in paths:
 pts=samples(control);verts=[];faces=[];sides=10;r=1.6
 # Open rounded trough with substantial fiberglass shell, lip rails and joints.
 for i,p in enumerate(pts):
  f=(pts[min(i+1,len(pts)-1)]-pts[max(i-1,0)]).normalized();right=Vector((0,1,0)).cross(f).normalized();up=f.cross(right).normalized()
  for outer in [False,True]:
   rr=r+(.085 if outer else 0)
   for j in range(sides+1):
    angle=math.pi+j/sides*math.tau;v=p+rr*(math.cos(angle)*right+math.sin(angle)*up);verts.append(list(v))
 stride=(sides+1)*2
 for i in range(len(pts)-1):
  for outer in [0,1]:
   for j in range(sides):
    if name=='MAGENTA' and pts[i].y>=49 and pts[i+1].y>=49 and j>=sides//2:continue
    a=i*stride+outer*(sides+1)+j;b=a+stride;faces.append((a,b,b+1,a+1) if outer==0 else (a,a+1,b+1,b))
  for j in ([0,sides//2] if name=="MAGENTA" and pts[i].y>=49 else []):
   a=i*stride+j;faces.append((a,a+sides+1,a+stride+sides+1,a+stride))
 o=surface(name+' smooth fiberglass flume',verts,faces,m)
 for poly in o.data.polygons:poly.use_smooth=True
 for i in range(0,len(pts)-1,40):
  p=pts[i];bottom=p.y-r
  if bottom>0:beam(name+' support pier',[p.x,0,p.z],[p.x,bottom-.08,p.z],.16,collision=True)
  # Thin flange rings, not a voxel representation.
  f=(pts[min(i+1,len(pts)-1)]-pts[max(i-1,0)]).normalized();right=Vector((0,1,0)).cross(f).normalized();up=f.cross(right).normalized()
  ring=[p+(r+.1)*(math.cos(math.pi+j/sides*math.tau)*right+math.sin(math.pi+j/sides*math.tau)*up) for j in range((sides//2 if name=="MAGENTA" and p.y>=49 else sides)+1)]
  for a,b in zip(ring,ring[1:]):beam(name+' flange',a,b,.026,m)
 rides.append({'name':name,'radius':r,'enclosed':name=='LIME','points':[list(p) for p in pts]})
 for a,b in zip(pts,pts[1:]):excavation.append({'start':list(a),'end':list(b),'radius':4.6})
 sign(name,[control[0][0],53.1,20],.65,m)
# Deep blue-rock pool cavern, with two receiving lanes and a shared lagoon.
# The terrain field carves the matching void; these are authored pool surfaces.
cube('Depths lagoon floor',[0,-90,-53],[76,.5,38],aqua)
for x in [-38,38]:cube('Lagoon rim',[x,-87.5,-53],[.6,5,38],blue)
for z in [-72,-34]:cube('Lagoon end coping',[0,-87.5,z],[76,5,.6],blue)
cube('Cavern dry promenade',[44,-86.15,-48],[11,.3,48],stone)
cube('Cavern south promenade',[0,-86.15,-75],[100,.3,6],stone)
cube('Cavern north promenade',[0,-86.15,-31],[100,.3,6],stone)
for x in [-33,33]:stairs('Lagoon walkout',x,-39,-89.75,-86,3,1)
caverns.append({'center':[0,-83,-52],'radii':[57,16,33]})
# A complete authored inner rock envelope keeps the large cavern enclosed
# beyond the local terrain extraction window. Geological excavation stays wider.
cv=[];cf=[];segments=40;bands=20
for j in range(bands+1):
 lat=-math.pi/2+j*math.pi/bands
 for i in range(segments):
  angle=i*math.tau/segments
  ripple=1+.015*math.sin(i*2.1+j*1.7)
  cv.append([54*math.cos(lat)*math.cos(angle)*ripple,-83+14.5*math.sin(lat),-52+31*math.cos(lat)*math.sin(angle)*ripple])
def in_shaft(p):
 p=Vector(p)
 for row in excavation:
  a,b=Vector(row['start']),Vector(row['end']);d=b-a;t=max(0,min(1,(p-a).dot(d)/max(1e-9,d.length_squared)))
  if (p-(a+t*d)).length<row['radius']+.7:return True
 # Wide passage from pool promenade into the timbered mine foot.
 return p.x>37 and p.z> -39 and p.y< -78
for j in range(bands):
 for i in range(segments):
  a=j*segments+i;b=j*segments+(i+1)%segments;c=b+segments;d=a+segments
  center=sum((Vector(cv[q]) for q in [a,b,c,d]),Vector())/4
  if not in_shaft(center):cf.append((a,b,c,d))
surface('Depths enclosing blue limestone cavern',cv,cf,blue)
sign('THE DEPTHS  /  CAVERN POOLS',[0,-80,-70],1.4,white)
# Forty-eight generous switchback flights, dug as a continuous mineshaft.
for level in range(24):
 y=-86+level*(86/24);direction=1 if level%2==0 else -1
 x=43 if level%2==0 else 48
 z=-26 if level%2==0 else -19.55
 end=stairs('Mine ascent %02d'%level,x,z,y,y+86/24,4,direction)
 cube('Mine landing',[45.5,y+86/24-.12,end+direction*1.5],[10,.24,3],stone)
 excavation.append({'start':[x,y+1.7,z],'end':[x,y+86/24+1.7,end],'radius':4.7})
 excavation.append({'start':[40,y+86/24+1.5,end+direction*1.5],'end':[51,y+86/24+1.5,end+direction*1.5],'radius':4.4})
 for zz in [z,(z+end)/2,end]:
  yy=y+(zz-z)*direction/1.8
  for xx in [x-2.2,x+2.2]:beam('Mineshaft timber upright',[xx,yy-.2,zz],[xx,yy+3.4,zz],.13,timber)
  beam('Mine timber lintel',[x-2.3,yy+3.4,zz],[x+2.3,yy+3.4,zz],.15,timber)
  cube('Mine amber lamp',[x+2,yy+2.7,zz],[.18,.32,.18],white,False)
sign('MINE STAIRS  /  SURFACE',[44,2,-10],.6,dark)
# Splash garden beneath the aerial slides: shallow wading water, spray arches,
# mushroom cascades, stepping stones and a central flowing runnel.
cube('Splash garden wading floor',[-22,-.18,3],[32,.22,28],aqua)
for x in [-35,-9]:
 for z in [-7,5,15]:cube('Splash stepping stone',[x,.15,z],[1.4,.3,1.4],stone)
for x,z in [(-29,-3),(-17,9)]:
 beam('Mushroom stem',[x,0,z],[x,2.6,z],.19,steel,True)
 bpy.ops.mesh.primitive_uv_sphere_add(segments=16,ring_count=6,radius=1,location=B([x,2.7,z]));o=bpy.context.object;o.name='Mushroom cascade canopy';o.scale=(2.3,2.3,.35);mark(o,lime if x< -20 else magenta)
 for j in range(16):
  angle=j*math.tau/16;a=[x+2.2*math.cos(angle),2.7,z+2.2*math.sin(angle)];b=[a[0],.1,a[2]]
  water_features.append({'start':a,'end':b,'width':.16})
for z in [-8,0,8]:
 for side in [-1,1]:
  x=-22+side*5;beam('Spray arch riser',[x,0,z],[x,1.3,z],.08,steel,True)
  points=[[x-side*5*t,1.3+2.8*math.sin(math.pi*t/2),z] for t in [j/12 for j in range(13)]]
  for a,b in zip(points,points[1:]):water_features.append({'start':a,'end':b,'width':.12})
for x in [-32,-27,-22,-17,-12]:water_features.append({'start':[x,.1,14],'end':[x,1.6,14],'width':.16})
sign('SPLASH GARDEN  /  Z SIT + SLIDE',[-22,2,18],.47,dark)
# Broad graded earth banks tie the raised park to the original landscape.
surface('West planted embankment',[[-55,0,-72],[-55,0,43],[-75,-14,65],[-75,-14,-90]],[(0,1,2,3)],hill)
surface('East planted embankment',[[53,0,43],[53,0,-72],[75,-14,-90],[75,-14,65]],[(0,1,2,3)],hill)
surface('South planted embankment',[[-55,0,-72],[53,0,-72],[75,-14,-90],[-75,-14,-90]],[(0,1,2,3)],hill)
for x0,x1 in [(-55,-4),(4,53)]:
 surface('Entry planted embankment',[[x0,0,43],[x1,0,43],[x1,-14,65],[x0,-14,65]],[(0,1,2,3)],hill)
# Natural-looking boulder banks cover the chamber perimeter; no wall across exits.
for x,z in [(6,z) for z in range(-65,-24,5)]+[(46,z) for z in range(-65,-53,5)]+[(x,-67) for x in range(8,47,5)]:
 bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1,radius=1,location=B([x,-5.8,z]));o=bpy.context.object;o.name='Grotto limestone bank';o.scale=(3.3,3.7,6.2);mark(o,rock)
for z in [-61,-53,-45]:
 cube('Cave warm path light',[39,-7.9,z],[.3,.2,.3],white,False)
# Park entry arch, benches and signage.
for x in [-6,6]:cube('Entrance pillar',[x,2.2,42],[.5,4.4,.5],stone)
cube('Entrance lintel',[0,4.3,42],[13,.6,.5],dark)
sign('W A T E R P A R K',[0,4.2,42.32],.68)
sign('DEPTHS POOLS  /  MINE STAIRS',[44,1.6,-16],.33,dark)
for x in [-43,-26,25]:
 cube('Bench seat',[x,.55,30],[4,.16,1],stone,False)
 for xx in [x-1.4,x+1.4]:cube('Bench foot',[xx,.25,30],[.2,.5,.7],steel,False)
# Pool water is rendered by Wormwood's native water pass, not these opaque assets.
pools=[{'min':[-37.5,-89.75,-71.5],'max':[-1,-87,-34.5]},{'min':[1,-89.75,-71.5],'max':[37.5,-87,-34.5]}, {'min':[-38,-.08,-11],'max':[-6,.12,17]}]
# Lazy river: four exact native basins form a broad rectangular circuit.
# Its planted island remains dry; no water rectangle covers the middle.
river=[([-132,1.5,-48],[-78,3,-42]),([-132,1.5,24],[-78,3,30]),([-132,1.5,-42],[-126,3,24]),([-84,1.5,-42],[-78,3,24])]
for basin in river:
 mn,mx=basin;cube('Lazy river ceramic bed',[(mn[0]+mx[0])/2,1.25,(mn[2]+mx[2])/2],[mx[0]-mn[0],.5,mx[2]-mn[2]],aqua)
for x in [-132,-78,-126,-84]:
 z=-9;length=78 if x in [-132,-78] else 66
 cube('Lazy river bank',[x,1.8,z],[.45,3.6,length],stone)
for z,w in [(-48,54),(30,54),(-42,42),(24,42)]:cube('Lazy river end bank',[-105,1.8,z],[w,3.6,.45],stone)
cube('River island',[-105,.9,-9],[42,1.8,66],hill)
cube('River bridge',[-66,3.45,8],[36,.3,5],stone)
stairs('River bridge approach',-49,8,0,3.6,4,1)
stairs('River wading entry',-129,18,1.5,3.6,3,1)
sign('LAZY RIVER  /  TUBES',[-105,4.5,30.3],.75,dark)
pools.extend({'min':a,'max':b} for a,b in river)
# Sculpted open funnel: alternating fiberglass sectors converge on the throat.
funnel_blue=mat('Funnel cobalt gelcoat',(.035,.18,.78),.22)
funnel_yellow=mat('Funnel sunshine gelcoat',(.98,.66,.035),.22)
fx,fz=98,-8
radii=[2,3.5,5,7,9,12,15,18]
def bowl_y(r):return 7+17*(r/18)**.9
for j in range(64):
 angle=j*math.tau/64;next_angle=(j+1)*math.tau/64
 for ra,rb in zip(radii,radii[1:]):
  surface('Funnel fiberglass sector',[[fx+r*math.cos(t),bowl_y(r),fz+r*math.sin(t)] for r,t in [(ra,angle),(rb,angle),(rb,next_angle),(ra,next_angle)]],[(0,1,2,3)],funnel_blue if (j//8)%2 else funnel_yellow)
 if not 14<=j<=18:beam('Funnel rim',[fx+18*math.cos(angle),24.1,fz+18*math.sin(angle)],[fx+18*math.cos(next_angle),24.1,fz+18*math.sin(next_angle)],.13,white,True)
for dx,dz in [(-12,-12),(-12,12),(12,-12),(12,12)]:beam('Funnel structural column',[fx+dx,0,fz+dz],[fx+dx,22,fz+dz],.3,steel,True)
# Separate access stair, launch platform and enclosed discharge throat.
stairs('Funnel access stair',65,-42,0,26,4,1)
cube('Funnel launch platform',[73,25.85,5],[12,.3,6],stone)
cube('Funnel access bridge',[65,25.85,6],[5,.3,5],stone)
sign('SUNSPIN  /  INNER TUBES',[79,28,7],.65,dark)
# Wide open entry chute reaches the bowl tangentially.
entry=[[79,27.5,5],[84,27,5],[89,26.4,6],[94,25.8,9],[98,25.48,10]]
spiral=[]
for j in range(1,97):
 t=j/96;r=18-16*t;angle=math.pi/2+t*math.tau*1.5
 spiral.append([fx+r*math.cos(angle),bowl_y(r)+1.48,fz+r*math.sin(angle)])
exit_path=[[98,bowl_y(2)-.02,-8],[98,8.5,-8],[98,7.5,-8]]
for j in range(1,17):
 t=j*math.pi/32;exit_path.append([98,7.5-3*math.sin(t),-8-3*(1-math.cos(t))])
exit_path += [list(p) for p in samples([[98,4.5,-11],[98,4.5,-17],[103,4.5,-24],[113,4.5,-33],[113,4.5,-43]])][1:]
def chute(name,points,closed=False):
 verts=[];faces=[];last_right=None
 for i,p in enumerate(points):
  f=(Vector(points[min(i+1,len(points)-1)])-Vector(points[max(i-1,0)])).normalized();right=Vector((0,1,0)).cross(f)
  if right.length<.01:right=last_right.copy() if last_right is not None else Vector((-1,0,0))
  right.normalize()
  if last_right is not None and right.dot(last_right)<0:right=-right
  last_right=right.copy();up=f.cross(right).normalized()
  for j in range(13):
   angle=math.pi+j*(math.tau if closed else math.pi)/12;verts.append(list(Vector(p)+(2.1 if closed else 1.6)*(math.cos(angle)*right+math.sin(angle)*up)))
 for i in range(len(points)-1):
  for j in range(12):a=i*13+j;faces.append((a,a+13,a+14,a+1))
 surface(name,verts,faces,funnel_blue)
chute('Funnel entry trough',entry);chute('Funnel enclosed discharge',exit_path,True)
rides.append({'name':'SUNSPIN','radius':1.6,'enclosed':False,'points':entry+spiral+exit_path[1:]})
cube('Funnel catch pool bed',[113,1.75,-48],[24,.5,20],aqua)
for x in [101,125]:cube('Funnel catch side',[x,2.5,-48],[.4,2,20],stone)
cube('Funnel catch far end',[113,2.5,-58],[24,2,.4],stone)
for x in [105.5,120.5]:cube('Funnel catch inlet coping',[x,2.5,-38],[9,2,.4],stone)
pools.append({'min':[101,2,-58],'max':[125,3,-38]})
stairs('Funnel pool walkout',122,-52,2,3.6,3,1)
cube('Funnel approach promenade',[69,-.2,-33],[32,.4,12],stone)
# Editable inflatable tube stock, including handles; these are not collision obstructions.
for x,z in [(72,4),(75,4),(78,4),(-88,17),(-88,20)]:
 bpy.ops.mesh.primitive_torus_add(major_segments=24,minor_segments=8,major_radius=.65,minor_radius=.22,location=B([x,26.25 if x>0 else 2.1,z]));o=bpy.context.object;o.name='Inflatable riding tube';mark(o,funnel_yellow,False)
 for dx in [-.65,.65]:beam('Tube hand grip',[x+dx-.08,26.52 if x>0 else 2.37,z],[x+dx+.08,26.52 if x>0 else 2.37,z],.035,dark)

# Export the same evaluated Blender triangles for rendering and collision.
vertices=[];triangles=[]
for o in objects:
 if o.type!='MESH':continue
 o.data.calc_loop_triangles();m=o.data.materials[0];c=list(m.diffuse_color[:3]);mw=o.matrix_world
 for t in o.data.loop_triangles:
  tri=[]
  for vi in t.vertices:
   v=mw@o.data.vertices[vi].co;p=[round(v.x,5),round(v.z,5),round(-v.y,5)];vertices.append(p+[round(a,5) for a in c]+[0]);tri.append(p)
  if o.get('collision',False):triangles.append(tri)
asset={'schema_version':1,'vertices':vertices,'collision':triangles,'rides':rides,'pools':pools,'water_features':water_features,'excavation':excavation,'caverns':caverns,'lazy_river':river,'bounds':[[-133,-91,-79],[126,55,45]],'source':'Art/Waterpark/Waterpark.blend'}
excavations={'tunnels':excavation,'chambers':caverns}
(ASSET/'excavation.json').write_text(json.dumps(excavations,separators=(',',':')))
cave_path=ROOT/'Assets/Procedures/caves.patch.json';cave_profile=json.loads(cave_path.read_text());cave_profile['waterpark_excavation']=excavations;cave_path.write_text(json.dumps(cave_profile,indent=2)+'\n')
(ASSET/'waterpark.json').write_text(json.dumps(asset,separators=(',',':')))
# Readable master + interchange.
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Waterpark.blend'))
bpy.ops.export_scene.gltf(filepath=str(ART/'Waterpark.glb'),export_format='GLB',use_selection=False)
world=bpy.context.scene.world;world.color=(.3,.3,.3)
bpy.ops.object.light_add(type='SUN',location=(0,0,65));bpy.context.object.rotation_euler=(.35,-.5,-.6);bpy.context.object.data.energy=3
bpy.ops.object.light_add(type='AREA',location=(0,5,40));bpy.context.object.data.energy=1800;bpy.context.object.data.shape='DISK';bpy.context.object.data.size=40
bpy.ops.object.camera_add(location=B([-120,100,125]));cam=bpy.context.object;cam.rotation_euler=(Vector(B([0,8,-10]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=320;bpy.context.scene.camera=cam
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=24;scene.render.resolution_x=1400;scene.render.resolution_y=1100;scene.render.resolution_percentage=100
scene.render.filepath=str(ART/'overview.png');scene.world.use_nodes=True;scene.world.node_tree.nodes['Background'].inputs[0].default_value=(.45,.58,.7,1);scene.world.node_tree.nodes['Background'].inputs[1].default_value=.5
# Water preview only; excluded from runtime asset/collision.
preview=mat('Preview water',(.025,.43,.56),.15)
for pool in pools:
 mn,mx=pool['min'],pool['max'];cube('Preview water only',[(mn[0]+mx[0])/2,mx[1],(mn[2]+mx[2])/2],[mx[0]-mn[0],.03,mx[2]-mn[2]],preview,False)
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Waterpark.blend'))
bpy.ops.render.render(write_still=True) if not os.getenv('WORMWOOD_SKIP_PREVIEWS') else None
# Underground cutaway preview with the same authored assets.
cam.location=B([30,-80,-40]);cam.rotation_euler=(Vector(B([-9,-85,-55]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='PERSP';cam.data.lens=20
bpy.ops.object.light_add(type='AREA',location=B([0,-76,-50]));bpy.context.object.data.energy=5000;bpy.context.object.data.size=20
scene.render.filepath=str(ART/'depths.png');bpy.ops.render.render(write_still=True) if not os.getenv('WORMWOOD_SKIP_PREVIEWS') else None
print('WATERPARK',len(vertices)//3,'triangles;',len(triangles),'collision triangles')
