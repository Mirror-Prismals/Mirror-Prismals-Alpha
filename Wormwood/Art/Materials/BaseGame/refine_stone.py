"""Irregular mineral grain and restrained bedding, without regular sine-wave striping."""
from pathlib import Path
import bpy,numpy as np,math,json
ROOT=Path(__file__).resolve().parents[3];N=256
v,u=np.mgrid[0:N,0:N]/N
rng=np.random.default_rng(719)
def noise(k):
 a=rng.random((k,k));x=u*k;y=v*k;ix=x.astype(int);iy=y.astype(int);fx=x-ix;fy=y-iy;fx=fx*fx*(3-2*fx);fy=fy*fy*(3-2*fy)
 return (a[iy%k,ix%k]*(1-fx)+a[iy%k,(ix+1)%k]*fx)*(1-fy)+(a[(iy+1)%k,ix%k]*(1-fx)+a[(iy+1)%k,(ix+1)%k]*fx)*fy
field=sum(noise(k)*w for k,w in [(4,.32),(9,.28),(23,.21),(61,.12),(119,.07)])
field=np.clip((field-.5)*1.8+.5,0,1)
paths=[p for p in (ROOT/'Art/Understory').glob('*.blend') if any(s in p.name for s in ['sandstone','shale','streamstone','Woodland_Expansion'])]
for path in paths:
 bpy.ops.wm.open_mainfile(filepath=str(path),load_ui=False,use_scripts=False)
 changed=0
 for m in bpy.data.materials:
  if m.get('base_game_surface_family')!='rock':continue
  base=np.array(m.diffuse_color[:3]);rough=m.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value
  h=field if 'streamstone' in m.name else field*.92+.08*(.5+.5*np.sin(math.tau*(v*21+noise(6)*.30)))
  for node in m.node_tree.nodes:
   if node.type=='BUMP':node.inputs['Distance'].default_value=.0005 if 'streamstone' in m.name else .0012
   if node.type!='TEX_IMAGE' or not node.image:continue
   if node.name=='Authored albedo':a=base[None,None,:]*(.84+.30*h[:,:,None])
   elif node.name=='Authored roughness':a=np.repeat(np.clip(rough+(h-.5)*.10,.12,.98)[:,:,None],3,axis=2)
   elif node.name=='Authored relief':a=np.repeat(h[:,:,None],3,axis=2)
   else:continue
   rgba=np.concatenate((a,np.ones((N,N,1))),axis=2).astype('f');node.image.pixels.foreach_set(rgba.ravel());node.image.pack()
  m['base_game_surface_revision']=2;changed+=1
 if changed:bpy.ops.wm.save_as_mainfile(filepath=str(path))
 print('MINERAL_GRAIN',path.name,changed,flush=True)
