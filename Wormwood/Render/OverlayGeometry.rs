//! Display triangles for desktop UI, the virtual pointer, and baked drag artwork.
//! Font pixels are an offline asset; no font rasterizer or scene lighting runs here.
use std::{collections::BTreeMap,path::Path};
use serde_json::Value;
pub(super) struct Atlas {pub width:u32,pub height:u32,pub pixels:Vec<u8>,glyphs:BTreeMap<char,(usize,f64)>,languages:BTreeMap<String,[f64;4]>,logo:[f64;4],title_logo:Option<[f64;4]>,drag:BTreeMap<String,[f64;4]>}
impl Atlas {
 pub fn load(root:&Path)->Result<Self,String>{
  let root=root.join("Procedures/Fonts/DesktopOverlay");
  let v:Value=serde_json::from_slice(&std::fs::read(root.join("atlas.json")).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
  let width=v["width"].as_u64().filter(|v|*v==1024).ok_or("overlay atlas width")? as u32;
  let height=v["height"].as_u64().filter(|v|*v==640||*v==1024||*v==1536).ok_or("overlay atlas height")? as u32;
  let pixels=std::fs::read(root.join("atlas.rgba8")).map_err(|e|e.to_string())?;
  if pixels.len()!=width as usize*height as usize*4{return Err("overlay atlas byte count".into());}
  let mut glyphs=BTreeMap::new();
  for (i,g) in v["glyphs"].as_array().ok_or("overlay glyphs")?.iter().enumerate(){
   let ch=g["code"].as_u64().and_then(|n|char::from_u32(n as u32)).ok_or("overlay glyph code")?;
   let advance=g["advance"].as_f64().filter(|n|n.is_finite()&&*n>=0.&&*n<=64.).ok_or("overlay glyph advance")?;
   glyphs.insert(ch,(i,advance));
  }
  let logo=[0.,448.,140.,140.];
  let in_atlas=|value:&Value| bounds(value).filter(|r|r[0]>=0.&&r[1]>=0.&&r[0]+r[2]<=width as f64&&r[1]+r[3]<=height as f64);
  let mut drag:BTreeMap<_,_>=v["drag"].as_object().into_iter().flatten()
   .filter_map(|(name,rect)|Some((name.clone(),in_atlas(rect)?))).collect();
  // Older installs already have the original Edison cell.
  if let Some(rect)=in_atlas(&v["edison"]){drag.entry("Edison".into()).or_insert(rect);}
  // Old atlases lack these cells. Keep the original glyph fallback for them.
  let languages=v["language_labels"].as_object().into_iter().flatten()
   .filter_map(|(name,rect)|Some((name.clone(),in_atlas(rect)?))).collect();
  Ok(Self{width,height,pixels,glyphs,languages,logo,title_logo:in_atlas(&v["title_logo"]),drag})
 }
}
pub(super) struct Geometry {pub vertices:Vec<[f32;8]>,size:[f64;2],clip:[f64;4],white:[f64;2]}
impl Geometry {
 fn new(size:[f64;2],atlas:&Atlas)->Self{Self{vertices:Vec::new(),size,clip:[0.,0.,size[0],size[1]],white:[(atlas.width as f64-0.5)/atlas.width as f64,(atlas.height as f64-0.5)/atlas.height as f64]}}
 fn vertex(&self,p:[f64;2],uv:[f64;2],c:[f32;4])->[f32;8]{[(2.*p[0]/self.size[0]-1.)as f32,(1.-2.*p[1]/self.size[1])as f32,uv[0]as f32,uv[1]as f32,c[0],c[1],c[2],c[3]]}
 fn quad(&mut self,r:[f64;4],uv:[f64;4],c:[f32;4]){
  if r[2]<=0.||r[3]<=0.{return;}
  let x=r[0].max(self.clip[0]);let y=r[1].max(self.clip[1]);let right=(r[0]+r[2]).min(self.clip[0]+self.clip[2]);let bottom=(r[1]+r[3]).min(self.clip[1]+self.clip[3]);
  if right<=x||bottom<=y{return;}
  let u=|p:f64|uv[0]+(p-r[0])/r[2]*uv[2];let v=|p:f64|uv[1]+(p-r[1])/r[3]*uv[3];
  for p in [[x,y],[right,y],[right,bottom],[x,y],[right,bottom],[x,bottom]]{self.vertices.push(self.vertex(p,[u(p[0]),v(p[1])],c));}
 }
 fn rect(&mut self,r:[f64;4],c:[f32;4]){self.quad(r,[self.white[0],self.white[1],0.,0.],c);}
 // Clip convex display polygons before triangulating; alpha remains straight
 // source alpha, matching Audiopint/egui's translucent overlay composition.
 fn polygon(&mut self,points:&[[f64;2]],c:[f32;4]){
  let mut p=points.to_vec();
  for (axis,bound,lower) in [(0,self.clip[0],true),(0,self.clip[0]+self.clip[2],false),(1,self.clip[1],true),(1,self.clip[1]+self.clip[3],false)]{
   let mut out=Vec::new();if p.is_empty(){return;}
   let mut prev=*p.last().unwrap();
   for &next in &p{let inside=|v:[f64;2]|if lower{v[axis]>=bound}else{v[axis]<=bound};
    if inside(prev)!=inside(next){let t=(bound-prev[axis])/(next[axis]-prev[axis]);out.push([prev[0]+t*(next[0]-prev[0]),prev[1]+t*(next[1]-prev[1])]);}
    if inside(next){out.push(next);}prev=next;
   }p=out;
  }
  for i in 1..p.len().saturating_sub(1){for v in [p[0],p[i],p[i+1]]{self.vertices.push(self.vertex(v,self.white,c));}}
 }
 fn rounded_rect(&mut self,r:[f64;4],radius:f64,c:[f32;4]){
  let radius=radius.min(r[2]*0.5).min(r[3]*0.5).max(0.);if radius==0.{self.rect(r,c);return;}
  let mut points=Vec::new();
  for (x,y,a) in [(r[0]+r[2]-radius,r[1]+radius,-std::f64::consts::FRAC_PI_2),(r[0]+r[2]-radius,r[1]+r[3]-radius,0.),(r[0]+radius,r[1]+r[3]-radius,std::f64::consts::FRAC_PI_2),(r[0]+radius,r[1]+radius,std::f64::consts::PI)]{
   for i in 0..=8{let angle=a+i as f64*std::f64::consts::FRAC_PI_2/8.;points.push([x+angle.cos()*radius,y+angle.sin()*radius]);}
  }self.polygon(&points,c);
 }
 fn disk(&mut self,r:[f64;4],c:[f32;4]){
  let center=[r[0]+r[2]*0.5,r[1]+r[3]*0.5];
  for i in 0..48{let angle=|n:usize|n as f64*std::f64::consts::TAU/48.;let point=|a:f64|[center[0]+a.cos()*r[2]*0.5,center[1]+a.sin()*r[3]*0.5];
   for p in [center,point(angle(i)),point(angle(i+1))]{self.vertices.push(self.vertex(p,self.white,c));}
  }
 }
 fn gradient(&mut self,r:[f64;4],colors:[[f32;4];4]){
  if r[2]<=0.||r[3]<=0.{return;}let x=r[0].max(self.clip[0]);let y=r[1].max(self.clip[1]);
  let right=(r[0]+r[2]).min(self.clip[0]+self.clip[2]);let bottom=(r[1]+r[3]).min(self.clip[1]+self.clip[3]);
  if right<=x||bottom<=y{return;}
  for p in [[x,y],[right,y],[right,bottom],[x,y],[right,bottom],[x,bottom]]{
   let u=((p[0]-r[0])/r[2])as f32;let v=((p[1]-r[1])/r[3])as f32;
   let c=std::array::from_fn(|i|(colors[0][i]*(1.-u)+colors[1][i]*u)*(1.-v)+(colors[3][i]*(1.-u)+colors[2][i]*u)*v);
   self.vertices.push(self.vertex(p,self.white,c));
  }
 }
 fn sprite(&mut self,dst:[f64;4],src:[f64;4],a:&Atlas){
  let (w,h)=(a.width as f64,a.height as f64);
  self.quad(dst,[src[0]/w,src[1]/h,src[2]/w,src[3]/h],[1.;4]);
 }
 fn sliced_sprite(&mut self,dst:[f64;4],src:[f64;4],dst_edge:[f64;2],src_fraction:[f64;2],a:&Atlas){
  for row in 0..3{
   for col in 0..3{
    let part=|r:[f64;4],edge:[f64;2]| {
     let xs=[r[0],r[0]+edge[0],r[0]+r[2]-edge[0],r[0]+r[2]];
     let ys=[r[1],r[1]+edge[1],r[1]+r[3]-edge[1],r[1]+r[3]];
     [xs[col],ys[row],xs[col+1]-xs[col],ys[row+1]-ys[row]]
    };
    self.sprite(part(dst,dst_edge),part(src,[src[2]*src_fraction[0],src[3]*src_fraction[1]]),a);
   }
  }
 }
 fn text(&mut self,text:&str,r:[f64;4],font:f64,c:[f32;4],a:&Atlas){
  self.label(text,r,font,c,a,true);
 }
 fn label(&mut self,text:&str,r:[f64;4],font:f64,c:[f32;4],a:&Atlas,center:bool){
  let scale=font/32.;
  for (line_index,line) in text.lines().enumerate(){
   let width:f64=line.chars().filter_map(|ch|a.glyphs.get(&ch).or_else(||a.glyphs.get(&'?'))).map(|(_,advance)|advance*scale).sum();
   let mut x=if center{r[0]+(r[2]-width)/2.}else{r[0]+3.};let baseline=r[1]+font+line_index as f64*font*1.15;
   for ch in line.chars(){if let Some(&(index,advance))=a.glyphs.get(&ch).or_else(||a.glyphs.get(&'?')){
    self.quad([x-4.*scale,baseline-44.*scale,64.*scale,64.*scale],[(index%16)as f64*64./a.width as f64,(index/16)as f64*64./a.height as f64,64./a.width as f64,64./a.height as f64],c);
    x+=advance*scale;
   }}
  }
 }
 fn triangle(&mut self,p:[[f64;2];3],c:[f32;4]){for point in p{self.vertices.push(self.vertex(point,self.white,c));}}
 fn reference_label(&mut self,text:&str,position:[f64;2],baseline:f64,font:f64,c:[f32;4],a:&Atlas){
  let scale=font/32.;let mut x=position[0];
  for ch in text.chars(){if let Some(&(index,advance))=a.glyphs.get(&ch).or_else(||a.glyphs.get(&'?')){
   self.quad([x-4.*scale,baseline-44.*scale,64.*scale,64.*scale],[(index%16)as f64*64./a.width as f64,(index/16)as f64*64./a.height as f64,64./a.width as f64,64./a.height as f64],c);x+=advance*scale;
  }}
 }
}
pub(super) fn build(a:&Atlas,size:[f64;2],menu:Option<&crate::pause_menu::Frame>,pointer:Option<crate::platform_pointer::EdgePointer>)->Geometry{
 let size=size.map(|v|if v.is_finite(){v.max(1.)}else{1.});let mut g=Geometry::new(size,a);
 if let Some(m)=menu{
  if let Some(title)=&m.title_screen {
   g.rect([0.,0.,size[0],size[1]],[0.,0.,0.,0.16]);
   if let Some(src)=a.title_logo{for i in 0..72{let t=i as f64/72.;let r=m.logo;g.sprite([r[0]+(t*18.+title.seconds*1.1).sin()*8.,r[1]+r[3]*t,r[2],r[3]/72.+0.5],[src[0],src[1]+src[3]*t,src[2],src[3]/72.],a);}}
   for path in &title.scope{for pair in path.windows(2){let [p,q]=[pair[0],pair[1]];let dx=q[0]-p[0];let dy=q[1]-p[1];let length=dx.hypot(dy).max(0.001);let n=[-dy/length*0.7,dx/length*0.7];let [p0,p1,q0,q1]=[[p[0]+n[0],p[1]+n[1]],[p[0]-n[0],p[1]-n[1]],[q[0]+n[0],q[1]+n[1]],[q[0]-n[0],q[1]-n[1]]];g.triangle([p0,p1,q1],[0.5,1.,0.64,1.]);g.triangle([p0,q1,q0],[0.5,1.,0.64,1.]);}}
   g.text(&m.heading,m.title,26.,[1.;4],a);
   g.text(&title.subtitle,[m.title[0],m.title[1]+28.,m.title[2],25.],18.,[1.;4],a);
   if let Some(entry)=&title.entry{let r=[(size[0]-500.)/2.,m.clip[1]-48.,500.,36.];g.rect(r,[0.03,0.03,0.03,0.8]);g.text(&format!("{entry}|"),r,22.,[1.;4],a);}
   g.clip=m.clip;
   for row in &m.rows{let r=row.rect;g.rect([r[0],r[1]+3.,r[2],r[3]],[0.70,0.66,0.58,1.]);g.rect(r,if row.selected{[0.98,0.95,0.85,1.]}else{[0.90,0.88,0.82,1.]});g.text(&row.label,[r[0]+4.,r[1]+3.,r[2]-8.,r[3]-6.],23.,[0.1,0.1,0.1,1.],a);}
   return g;
  }
  g.rect([0.,0.,size[0],size[1]],[0.015,0.015,0.015,0.78]);
  if let Some(src)=a.title_logo{for i in 0..72{let t=i as f64/72.;let r=m.logo;g.sprite([r[0]+(t*18.+m.animation_seconds*1.1).sin()*8.,r[1]+r[3]*t,r[2],r[3]/72.+0.5],[src[0],src[1]+src[3]*t,src[2],src[3]/72.],a);}}
  else{g.quad(m.logo,[a.logo[0]/a.width as f64,a.logo[1]/a.height as f64,a.logo[2]/a.width as f64,a.logo[3]/a.height as f64],[1.;4]);}
  if m.show_prismals{g.text("prismals",m.brand,28.,[0.18,1.,0.32,1.],a);}g.text(&m.heading,m.title,26.,[1.;4],a);
  g.clip=m.clip;
  for row in &m.rows{
   let r=row.rect;g.rect([r[0],r[1]+4.,r[2],r[3]],[0.81,0.78,0.72,1.]);
   g.rect(r,if row.selected{[0.96,0.94,0.88,1.]}else{[0.90,0.88,0.83,1.]});
   g.rect([r[0],r[1],r[2],2.],[1.,1.,1.,0.6]);
   let color=if row.enabled{0.12}else{0.45};
   if let Some(value)=row.control{
    g.text(&row.label,[r[0]+4.,r[1]+2.,r[2]-8.,r[3]*0.52],21.,[color,color,color,1.],a);
    let left=r[0]+20.;let width=(r[2]-40.).max(1.);let y=r[1]+r[3]-13.;
    g.rect([left,y,width,4.],[0.18,0.19,0.18,1.]);
    g.rect([left,y,width*value.clamp(0.,1.),4.],[0.30,0.78,0.34,1.]);
    g.rect([left+width*value.clamp(0.,1.)-3.,y-5.,6.,14.],[0.12,0.13,0.12,1.]);
    g.rect([left+width*value.clamp(0.,1.)-2.,y-4.,4.,12.],[0.84,0.90,0.82,1.]);
   }else{g.text(&row.label,[r[0]+4.,r[1]+3.,r[2]-8.,r[3]-6.],24.,[color,color,color,1.],a);}
  }
  g.text(&m.help,m.help_rect,22.,[1.;4],a);g.clip=[0.,0.,size[0],size[1]];
  g.text(&m.notice,m.footer,18.,[0.85,0.85,0.85,1.],a);
 }else if let Some(p)=pointer.filter(|p|p.visible){
  // Logical pixels throughout. One atlas, arrow shape and distance readout
  // for every WebGPU desktop. Scale the whole bubble only for tiny windows.
  let scale = (size[0].min(size[1])/68.).min(1.);
  let radius = 34.*scale;
  let [x,y] = std::array::from_fn(|i|p.anchor[i].clamp(radius,(size[i]-radius).max(radius)));
  let distance = p.overflow[0].hypot(p.overflow[1]);
  let [dx,dy] = p.overflow.map(|n|n/distance);
  let white=[1.;4];
  for (r,color) in [(33.,[0.55,0.88,1.,1.]),(31.,[0.07,0.16,0.22,1.])] {
      let r=r*scale;
      g.disk([x-r,y-r,2.*r,2.*r],color);
  }
  let point=|along:f64,across:f64| [x+scale*(along*dx-across*dy),y+scale*(along*dy+across*dx-10.)];
  g.polygon(&[point(-9.,-1.4),point(2.,-1.4),point(2.,1.4),point(-9.,1.4)],white);
  g.triangle([point(10.,0.),point(1.,-6.),point(1.,6.)],white);
  let label=format!("{distance:.0} px");
  let width:f64=label.chars().filter_map(|ch|a.glyphs.get(&ch)).map(|(_,advance)|advance).sum();
  let font=scale*(13_f64).min(50.*32./width.max(1.));
  g.text(&label,[x-radius,y+scale,2.*radius,16.*scale],font,white,a);
 }
 g
}
fn bounds(value: &Value) -> Option<[f64;4]> {
 let rect: [f64;4] = serde_json::from_value(value.clone()).ok()?;
 (rect.iter().all(|v| v.is_finite()) && rect[2] > 0. && rect[3] > 0.).then_some(rect)
}

fn color(item: &Value) -> [f32;4] {
 let channel = |i: usize| (item["color"][i].as_f64().unwrap_or(255.) / 255.).clamp(0.,1.) as f32;
 [channel(0),channel(1),channel(2),item["alpha"].as_f64().unwrap_or(1.).clamp(0.,1.) as f32]
}

pub(crate) fn has_drag_label(label:&Value)->bool{
 label["position"].is_array()&&label["text"].as_str().is_some_and(|text|!text.is_empty())
}

fn draw_drag(g:&mut Geometry,a:&Atlas,drag:&Value){
 if !has_drag_label(drag){return;}
 let Ok([x,y])=serde_json::from_value::<[f64;2]>(drag["position"].clone()) else{return;};
 if !x.is_finite()||!y.is_finite(){return;}
 let scale=[0,1].map(|axis|drag["scale"][axis].as_f64().unwrap_or(1.).clamp(0.01,8.));
 let (asset,size,edge,source_edge)=match drag["preview"].as_str(){
  Some("audio")=>("Panel0",[24.,96.],[4.,4.],[0.2,0.2]),
  Some("midi"|"cc"|"cc3d"|"mida"|"varispeed")=>("Panel0",[24.,64.],[4.,4.],[0.2,0.2]),
  Some("comp")=>("CompLaneIvory",[24.,64.],[4.,4.],[0.2,0.2]),
  Some("matrix"|"mix"|"channel")=>("GemMeter_Ivory",[22.,160.],[0.,2.],[0.,12./180.]),
  Some("plugin") if drag["edison_style"]=="2d"&&a.drag.contains_key("Edison2D")=>("Edison2D",[130.,130.],[0.;2],[0.;2]),
  Some("plugin")=>("Edison",[130.,130.],[0.;2],[0.;2]),
  Some("eq")=>("StockEQ0",[300.,300.*168./230.],[0.;2],[0.;2]),
  Some("tape")=>{
   let asset=match drag["clip_finish"].as_str(){
    Some("black-aluminum")=>"BlackAluminumClip",
    Some("liquid-ink"|"porcelain"|"porcelain-bare")=>"LiquidInkClip",
    _=>"AluminumClip",
   };
   (asset,[220.,72.],[0.;2],[0.;2])
  }
  _=>("",[0.;2],[0.;2],[0.;2]),
 };
 if let Some(mut src)=a.drag.get(asset).copied(){
  if asset=="Edison" {
   for axis in 0..2 {
    src[axis+2]*=drag["edison_crop"][axis].as_f64().unwrap_or(1.).clamp(0.01,1.);
   }
  }
  let w=size[0]*scale[0];let h=size[1]*scale[1];
  let dst=[x,y,w,h];
  if edge==[0.;2]{g.sprite(dst,src,a);}
  else{g.sliced_sprite(dst,src,[edge[0]*scale[0],edge[1]*scale[1]],source_edge,a);}
  if let Some(wave)=drag["wave"].as_array().filter(|wave|drag["preview"]=="tape"&&!wave.is_empty()){
   let step=204.*scale[0]/wave.len() as f64;
   for (i,point) in wave.iter().enumerate(){
    if let (Some(lo),Some(hi))=(point[0].as_f64(),point[1].as_f64()){
     g.rect([x+8.*scale[0]+(i as f64+0.5)*step,y+h*0.5-hi*22.*scale[1],
      scale[0],((hi-lo)*22.).max(0.7)*scale[1]],[0.88,0.68,0.23,1.]);
    }
   }
  }
 }else if let Some(text)=drag["text"].as_str(){
  g.label(text,[x,y,220.*scale[0],24.*scale[1]],16.*scale[1],[1.;4],a,false);
 }
}

// The GPU compositor receives the same validated graph packets as the
// platform text surface. Draw controls from their exact picking rectangles.
fn stock_graph(g: &mut Geometry, a: &Atlas, v: &Value) {
    let (Some([x, y, w, h]), Some([px, py, pw, ph])) = (bounds(&v["rect"]), bounds(&v["plot"]))
    else {
        return;
    };
    let scale = v["scale"].as_f64().unwrap_or(1.);
    let text = [0.96, 0.94, 0.89, 1.];
    let accent = if v["bypassed"] == true {
        [0.51, 0.54, 0.55, 1.]
    } else {
        [0.99, 0.68, 0.26, 1.]
    };
    let bed = [0.038, 0.049, 0.063, 0.95];
    let button = [0.12, 0.15, 0.18, 0.96];
    let caption = |g: &mut Geometry, txt: &str, r: [f64; 4], sz: f64, tint: [f32; 4]| {
        let width = txt
            .chars()
            .filter_map(|ch| a.glyphs.get(&ch))
            .map(|(_, advance)| advance)
            .sum::<f64>();
        let fit = if width > 0. {
            ((r[2] - 4. * scale) * 32. / width).max(1.)
        } else {
            sz * scale
        };
        g.label(txt, r, (sz * scale).min(fit), tint, a, true);
    };
    for (key, title) in [
        ("bypass", if v["bypassed"] == true { "OFF" } else { "ON" }),
        ("remove", "×"),
        ("phase", v["phase_label"].as_str().unwrap_or("")),
    ] {
        if let Some(r) = bounds(&v[key]) {
            g.rounded_rect(r, 4. * scale, button);
            caption(
                g,
                title,
                r,
                11.,
                if key == "bypass" { accent } else { text },
            );
        }
    }
    if v["vu_meter"] != true {
        let tw = if v["phase"].is_array() {
            w - 68. * scale
        } else {
            w
        };
        caption(
            g,
            v["title"].as_str().unwrap_or(""),
            [x, y, tw, 27. * scale],
            12.,
            text,
        );
    }
    g.rounded_rect([px, py, pw, ph], 3. * scale, bed);
    for (r, label) in v["slopes"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(v["slope_labels"].as_array().into_iter().flatten())
    {
        if let Some(rect) = bounds(r) {
            g.rounded_rect(rect, 3. * scale, button);
            caption(g, label.as_str().unwrap_or(""), rect, 10., text);
        }
    }
    for field in v["controls"].as_array().into_iter().flatten() {
        if let Some(r) = bounds(&field["rect"]) {
            g.rounded_rect(r, 3. * scale, button);
            caption(g, field["label"].as_str().unwrap_or(""), r, 10., text);
        }
    }
    if let Some(pos) = v["position"].as_f64() {
        let fraction = if v["tuner"] == true {
            pos + 0.5
        } else if v["balance_pan"] == true {
            pos * 0.5 + 0.5
        } else {
            pos
        };
        let middle = py + ph * 0.5;
        if v["vu_meter"] == true {
            for i in 0..32 {
                let active = (i as f64) < fraction * 32.;
                let c = if !active {
                    button
                } else if i > 27 {
                    [1., 0.25, 0.12, 1.]
                } else if i > 21 {
                    accent
                } else {
                    [0.25, 0.81, 0.58, 1.]
                };
                g.rect(
                    [
                        px + i as f64 * pw / 32.,
                        middle - ph * 0.21,
                        pw / 38.,
                        ph * 0.42,
                    ],
                    c,
                );
            }
        } else {
            g.rect([px, middle, pw, 1.5 * scale], button);
            g.rect(
                [
                    px + pw * 0.5 - scale,
                    middle - 4. * scale,
                    2. * scale,
                    9. * scale,
                ],
                text,
            );
            g.disk(
                [
                    px + fraction * pw - 4. * scale,
                    middle - 4. * scale,
                    8. * scale,
                    8. * scale,
                ],
                accent,
            );
            let label = if v["tuner"] == true {
                &v["note"]
            } else {
                &v["reading"]
            };
            caption(
                g,
                label.as_str().unwrap_or(""),
                [px, py, pw, ph * 0.45],
                15.,
                accent,
            );
            if v["tuner"] == true {
                caption(
                    g,
                    v["reading"].as_str().unwrap_or(""),
                    [px, middle + 4. * scale, pw, ph * 0.4],
                    10.,
                    text,
                );
            }
        }
    }
    if let Some(points) = v["response"].as_array() {
        let prior = g.clip;
        let x0 = px.max(prior[0]);
        let y0 = py.max(prior[1]);
        g.clip = [
            x0,
            y0,
            (px + pw).min(prior[0] + prior[2]) - x0,
            (py + ph).min(prior[1] + prior[3]) - y0,
        ];
        if g.clip[2] > 0. && g.clip[3] > 0. {
            g.rect([px, py + ph * 0.5, pw, scale], button);
            for pair in points.windows(2) {
                let coords = |p: &Value| [p[0].as_f64().unwrap_or(0.), p[1].as_f64().unwrap_or(0.)];
                let [x0, y0] = coords(&pair[0]);
                let [x1, y1] = coords(&pair[1]);
                g.polygon(
                    &[
                        [x0, y0 - scale],
                        [x1, y1 - scale],
                        [x1, y1 + scale],
                        [x0, y0 + scale],
                    ],
                    accent,
                );
            }
            for x in v["edges"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
            {
                let y = v["gain_y"].as_f64().unwrap_or(py);
                g.disk(
                    [x - 4. * scale, y - 4. * scale, 8. * scale, 8. * scale],
                    text,
                );
            }
        }
        g.clip = prior;
    }
}

pub(super) fn build_workstation(a:&Atlas,size:[f64;2],menu:Option<&crate::pause_menu::Frame>,pointer:Option<crate::platform_pointer::EdgePointer>,surface:&Value,drag:&Value)->Geometry {
 if menu.is_some() { return build(a,size,menu,pointer); }
 let mut geometry=build(a,size,None,None);
 let screen=geometry.clip;
 for group in surface["groups"].as_array().into_iter().flatten() {
  let clip=bounds(&group["clip"]).unwrap_or(screen);
  geometry.clip=clip;
  for face in group["faces"].as_array().into_iter().flatten().chain(group["browser_faces"].as_array().into_iter().flatten()) {
   if let Some(rect)=bounds(&face["rect"]) {
    if let Ok(points)=serde_json::from_value::<[[f64;2];4]>(face["polygon"].clone()){geometry.polygon(&points,color(face));}
    else if face["circle"]==true{geometry.disk(rect,color(face));}
    else{geometry.rounded_rect(rect,face["radius"].as_f64().unwrap_or(0.),color(face));}
   }
  }
  for gradient in group["gradients"].as_array().into_iter().flatten(){
   if let (Some(rect),Ok(mut colors))=(bounds(&gradient["rect"]),serde_json::from_value::<[[f32;4];4]>(gradient["colors"].clone())){
    for c in &mut colors{for v in &mut c[..3]{*v/=255.;}}geometry.gradient(rect,colors);
   }
  }
  for graph in group["graphs"].as_array().into_iter().flatten(){stock_graph(&mut geometry,a,graph);}
  for label in group["labels"].as_array().into_iter().flatten() {
   let (Some(rect),Some(text))=(bounds(&label["rect"]),label["text"].as_str()) else { continue; };
   let mut size=label["size"].as_f64().unwrap_or(12.).clamp(1.,128.).min(rect[3]);
   if label["fit"]==true {
    let width: f64=text.chars().filter_map(|ch|a.glyphs.get(&ch).or_else(||a.glyphs.get(&'?'))).map(|(_,advance)|advance).sum();
    if width>0. { size=size.min(rect[2]*32./width); }
   }
   let x=clip[0].max(rect[0]);
   let y=clip[1].max(rect[1]);
   geometry.clip=[x,y,(clip[0]+clip[2]).min(rect[0]+rect[2])-x,(clip[1]+clip[3]).min(rect[1]+rect[3])-y];
   let name=text.strip_prefix("[x] ").unwrap_or(text);
   if let Some(&[u,v,w,h])=a.languages.get(name) {
    // These runs are already shaped in reading order, including RTL scripts.
    // Keep the selection badge independent of the language's writing direction.
    let badge=if text==name {0.} else {48.};
    let scale=(size/32.).min(rect[2]/(w+badge)).min(rect[3]/h);
    let left=rect[0]+(rect[2]-(w+badge)*scale)*0.5;
    let mid=rect[1]+rect[3]*0.5;
    if badge>0. { geometry.text("[x]",[left,mid-16.*scale,badge*scale,32.*scale],32.*scale,color(label),a); }
    geometry.quad([left+badge*scale,mid-h*scale*0.5,w*scale,h*scale],
      [u/a.width as f64,v/a.height as f64,w/a.width as f64,h/a.height as f64],color(label));
   }else if let (Ok(position),Some(baseline))=(serde_json::from_value::<[f64;2]>(label["reference_position"].clone()),label["baseline"].as_f64()){
    geometry.reference_label(text,position,baseline,size,color(label),a);
   }else{geometry.label(text,[rect[0],rect[1]+(rect[3]-size)*0.5,rect[2],size],size,color(label),a,label["center"]==true);}
   geometry.clip=clip;
  }
 }
 geometry.clip=screen;
 draw_drag(&mut geometry,a,drag);
 geometry.vertices.extend(build(a,size,None,pointer).vertices);
 geometry
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn language_labels_cover_every_catalog_name_and_selected_form(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let a=Atlas::load(root).unwrap();
  let catalog:Value=serde_json::from_slice(&std::fs::read(root.join("Procedures/Locales/catalog.json")).unwrap()).unwrap();
  for row in catalog.as_array().unwrap(){
   let name=row["name"].as_str().unwrap();
   let [x,y,w,h]=a.languages[name].map(|v|v as usize);
   assert!((y..y+h).any(|j|(x..x+w).any(|i|a.pixels[4*(j*a.width as usize+i)+3]>64)), "{name}");
   for prefix in ["","[x] "]{
    let surface=serde_json::json!({"groups":[{"labels":[{"text":format!("{prefix}{name}"),"rect":[0,0,264,38],"size":12}]}]});
    let g=build_workstation(&a,[300.,100.],None,None,&surface,&Value::Null);
    assert_eq!(g.vertices.len(),if prefix.is_empty(){6}else{24},"{name}");
   }
  }
 }
 #[test]fn translucent_border_uses_polygon_coverage_and_alpha(){
  let a=Atlas::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut g=Geometry::new([100.;2],&a);
  g.polygon(&[[0.,0.],[100.,0.],[100.,0.7],[0.,0.7]],[1.,1.,1.,55./255.]);
  assert_eq!(g.vertices.len(),6);assert!(g.vertices.iter().all(|v|v[1]>0.98&&(v[7]-55./255.).abs()<1e-6));
  g.vertices.clear();g.rounded_rect([0.,0.,100.,100.],8.,[230./255.,247./255.,1.,20./255.]);
  assert!(g.vertices.iter().all(|v|v[7]==20./255.));assert!(!g.vertices.iter().any(|v|v[0]==-1.&&v[1]==1.));
 }
 #[test]fn clipping_keeps_vertices_inside_the_screen(){let a=Atlas::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut g=Geometry::new([100.;2],&a);g.rect([-20.,-20.,200.,200.],[1.;4]);assert_eq!(g.vertices.len(),6);assert!(g.vertices.iter().all(|v|v[0].abs()<=1.&&v[1].abs()<=1.));}
 #[test]
 fn portable_drag_uses_the_component_artwork_and_clears() {
  let a=Atlas::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let draw=|label:&Value|build_workstation(&a,[800.,600.],None,None,&Value::Null,label);
  let mut preview=serde_json::json!({"text":"Plugin","position":[100.,80.],"preview":"plugin"});
  crate::workstation::plugin_inserts::style_drag(&mut preview,"2d");
  let flat=draw(&preview);
  crate::workstation::plugin_inserts::style_drag(&mut preview,"3d");
  let modeled=draw(&preview);
  let [x,y,w,h]=a.drag["Edison"];
  let u=modeled.vertices.iter().map(|v|v[2]*a.width as f32).fold(0.,f32::max) as f64;
  let v=modeled.vertices.iter().map(|v|v[3]*a.height as f32).fold(0.,f32::max) as f64;
  let [l,t,r,b]=crate::workstation::plugin_inserts::hardware().unwrap().footprint;
  let side=(u-x)/w*(r-l);
  assert!((side-160./112.).abs()<1e-5);
  assert!((side-(v-y)/h*(b-t)).abs()<1e-5);
  let [left,top,w,h]=a.drag["Edison2D"];
  assert_eq!(flat.vertices.len(),6);
  assert!(flat.vertices.iter().all(|v|{
   let (u,v)=(v[2]*a.width as f32,v[3]*a.height as f32);
   u>=left as f32 && u<=(left+w)as f32 && v>=top as f32 && v<=(top+h)as f32
  }));
  for (kind,asset,size,count) in [
   ("plugin","Edison",[130.,130.],6),("audio","Panel0",[24.,96.],54),
   ("midi","Panel0",[24.,64.],54),("cc","Panel0",[24.,64.],54),("cc3d","Panel0",[24.,64.],54),
   ("mida","Panel0",[24.,64.],54),("varispeed","Panel0",[24.,64.],54),
   ("comp","CompLaneIvory",[24.,64.],54),("matrix","GemMeter_Ivory",[22.,160.],18),
   ("mix","GemMeter_Ivory",[22.,160.],18),("channel","GemMeter_Ivory",[22.,160.],18),
  ]{
   let [x,y,w,h]=a.drag[asset];
   let row=a.width as usize*4;
   let start=y as usize*row+x as usize*4;
   assert!((0..h as usize).any(|line|a.pixels[start+line*row..start+line*row+w as usize*4]
    .chunks_exact(4).any(|p|p[3]!=0)),"{asset} has no visible pixels");
   let mut drag=serde_json::json!({"text":kind,"position":[100.,80.],"scale":[0.5,0.75],"preview":kind});
   let geometry=draw(&drag);
   assert_eq!(geometry.vertices.len(),count,"{kind}");
   assert!(geometry.vertices.iter().all(|v|v[2]>=x as f32/a.width as f32 && v[2]<=(x+w) as f32/a.width as f32));
   let x_right=geometry.vertices.iter().map(|v|v[0]).fold(f32::NEG_INFINITY,f32::max);
   let y_bottom=geometry.vertices.iter().map(|v|v[1]).fold(f32::INFINITY,f32::min);
   assert!((x_right-(2.*(100.+size[0]*0.5)/800.-1.)as f32).abs()<0.00001,"{kind} width");
   assert!((y_bottom-(1.-2.*(80.+size[1]*0.75)/600.)as f32).abs()<0.00001,"{kind} height");
   drag["position"]=serde_json::json!([200.,160.]);
   assert!(draw(&drag).vertices[0][0]>geometry.vertices[0][0]);
  }
  for label in [Value::Null,serde_json::json!({"cursor":{"active":true}})]{
   assert!(draw(&label).vertices.is_empty());
  }
 }
 #[test]
 fn pointer_indicator_stays_visible_at_every_edge() {
    let a=Atlas::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    for size in [[100.,100.],[40.,30.],[1800.,950.]] {
        for pos in [[-20.,5.],[size[0]+20.,5.],[5.,-20.],[5.,size[1]+20.],[-30.,-12.]] {
            let p=crate::platform_pointer::edge_pointer(pos,size,true,true,false,false);
            let g=build_workstation(&a,size,None,Some(p),&Value::Null,&Value::Null);
            assert!(g.vertices.len()>2*48*3+9,"ring, arrow and distance");
            assert!(g.vertices.iter().all(|v|v[0].abs()<=1.00001&&v[1].abs()<=1.00001));
            let hidden=crate::platform_pointer::edge_pointer(pos,size,true,false,false,true);
            assert!(build(&a,size,None,Some(hidden)).vertices.is_empty());
        }
    }
    let draw=|x|build(&a,[100.;2],None,Some(crate::platform_pointer::edge_pointer([x,50.],[100.;2],true,true,false,false))).vertices;
    assert_ne!(draw(-15.),draw(-25.),"distance must change even at the same edge");
 }
}
