// Cardinal's original transport glyphs used a square 150 px button. Preserve
// their proportions in normalized face coordinates so they scale with the button.
fn cardinalClassicTransportTriangle(point:vec2<f32>,size:f32,direction:f32)->bool{
 let height=size*0.86602540378;
 let x=point.x*direction;
 return x>=-height/3.0 && abs(point.y)<=(2.0/3.0-x/height)*size*0.5;
}

fn cardinalClassicTransportGlyph(uv:vec2<f32>,icon:f32)->bool{
 let point=uv-0.5;
 let size=0.8*0.85;
 if(icon==0.0){
  let triangle=cardinalClassicTransportTriangle(point-vec2<f32>(size*0.18,0.0),size,-1.0);
  let bar=abs(point-vec2<f32>(-size*0.42,0.0));
  return triangle || all(bar<=vec2<f32>(size*0.027,size*0.5));
 }
 if(icon==1.0){return max(abs(point.x),abs(point.y))<=size*0.5;}
 if(icon==2.0){return length(point)<=size*0.5;}
 if(icon==3.0){return cardinalClassicTransportTriangle(point,size,1.0);}
 return false;
}
