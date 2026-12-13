//! Approved clip finishes, baked once in Blender. No runtime lighting or baking.
use serde_json::Value;
use std::{io::Read, path::Path};

pub(super) struct Bank {
    pub pairs: Vec<(String,String,f32,[f32;4])>,
    pub gem_surface: [[f32;4];3],
    pub images: [[f32; 4]; 2],
    pub panel_base: [[f32;4];2],
    pub panel_grain: [[f32;4];2],
    pub perforation: [f32; 4],
    pub liquid: [f32; 4],
    pub ink_response: [f32; 4],
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    std::fs::File::open(path).map_err(|e| format!("Missing baked clip artwork {}: {e}",path.display()))?
        .take(limit as u64 + 1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len()>limit {return Err("Oversized baked clip artwork".into());}
    Ok(data)
}
impl Bank {
    pub fn load(root: &Path, base: usize) -> Result<(Self, Vec<u8>), String> {
        let dir=root.join("Art/AudioWorkstation/Baked/Clips");
        let manifest:Value=serde_json::from_slice(&read(&dir.join("manifest.json"),16384)?).map_err(|e|e.to_string())?;
        if manifest["schema"]!=2 {return Err("Invalid clip artwork schema".into());}
        let perforation:[f32;4]=serde_json::from_value(manifest["perforation"].clone()).map_err(|_|"Invalid clip perforation mapping")?;
        if perforation.iter().any(|v|!v.is_finite()||*v<=0.) || perforation[0]+perforation[1]>1. || perforation[3]>0.25 {return Err("Invalid clip perforation mapping".into());}
        let mut data=read(&dir.join("images.rgba8"),8*1024*1024)?;
        if data.is_empty() || data.len()%4!=0 {return Err("Invalid clip pixel storage".into());}
        let entries=manifest["entries"].as_array().filter(|a|a.len()==2).ok_or("Two clip finishes required")?;
        let mut images=[[0.;4];2];
        for (i,name) in ["aluminum","black-aluminum"].iter().enumerate() {
            let e=&entries[i];
            let n=|key:&str| e[key].as_u64().and_then(|v|usize::try_from(v).ok()).ok_or("Invalid clip artwork dimensions");
            let (offset,width,height)=(n("offset")?,n("width")?,n("height")?);
            if e["name"]!=*name || width==0 || width>2048 || height==0 || height>1024
                || offset.checked_add(width*height).is_none_or(|end|end>data.len()/4)
                || base.checked_add(offset).is_none_or(|v|v>u32::MAX as usize || v as f32 as usize != v) {
                return Err("Invalid clip artwork bounds".into());
            }
            images[i]=[(base+offset)as f32,width as f32,height as f32,0.];
        }
        let liquid_dir=root.join("Art/AudioWorkstation/Baked/LiquidInk");
        let liquid_manifest:Value=serde_json::from_slice(&read(&liquid_dir.join("manifest.json"),16384)?).map_err(|e|e.to_string())?;
        if liquid_manifest["schema"]!=1{return Err("Invalid Liquid Ink artwork schema".into());}
        let liquid_pixels=read(&liquid_dir.join("liquid-ink.rgba8"),4*1024*1024)?;
        let entries=liquid_manifest["entries"].as_array().filter(|e|e.len()==2).ok_or("Liquid Ink requires a carrier and reflection response")?;
        let mut liquid_images=[[0.;4];2];
        for (i,name) in ["liquid-ink-carrier","liquid-ink-response"].iter().enumerate(){
            let e=&entries[i];
            let n=|key:&str|e[key].as_u64().and_then(|v|usize::try_from(v).ok()).ok_or("Invalid Liquid Ink image dimensions");
            let (offset,width,height)=(n("offset")?,n("width")?,n("height")?);
            let address=base.checked_add(data.len()/4).and_then(|v|v.checked_add(offset)).ok_or("Liquid Ink image address overflow")?;
            if e["name"]!=*name || width==0 || width>2048 || height==0 || height>1024
                || offset.checked_add(width*height).is_none_or(|end|end>liquid_pixels.len()/4)
                || address>u32::MAX as usize || address as f32 as usize!=address{
                return Err("Invalid Liquid Ink image bounds".into());
            }
            liquid_images[i]=[address as f32,width as f32,height as f32,0.];
        }
        if liquid_pixels.len()%4!=0{return Err("Invalid Liquid Ink pixel storage".into());}
        data.extend_from_slice(&liquid_pixels);
        // Black/white material responses share the carrier's dimensions. The
        // black layer's alpha is the interior-only mask, not image coverage.
        let color=&liquid_manifest["interior_color"];
        let (width,height)=(liquid_images[0][1] as usize,liquid_images[0][2] as usize);
        if color["width"].as_u64()!=Some(width as u64)||color["height"].as_u64()!=Some(height as u64){return Err("Invalid Liquid Ink color-layer dimensions".into());}
        let layers=read(&liquid_dir.join("color-layers.rgba8"),8*1024*1024)?;
        if layers.len()!=width*height*8{return Err("Invalid Liquid Ink color-layer storage".into());}
        let address=base.checked_add(data.len()/4).ok_or("Liquid Ink color address overflow")?;
        if address>u32::MAX as usize||address as f32 as usize!=address{return Err("Invalid Liquid Ink color address".into());}
        liquid_images[0][3]=address as f32;
        data.extend_from_slice(&layers);
        let panel_dir=root.join("Art/AudioWorkstation/Baked/PanelMetals");
        let manifest:Value=serde_json::from_slice(&read(&panel_dir.join("manifest.json"),16384)?).map_err(|e|e.to_string())?;
        if manifest["schema"]!=1{return Err("Invalid panel metal schema".into());}
        let pixels=read(&panel_dir.join("images.rgba8"),8*1024*1024)?;
        let start=base.checked_add(data.len()/4).ok_or("Panel metal address overflow")?;
        let mut panel_base=[[0.;4];2];let mut panel_grain=[[0.;4];2];
        for (i,name) in ["aluminum","black-aluminum"].iter().enumerate(){
            let entry=&manifest["entries"][i];if entry["name"]!=*name{return Err("Invalid panel metal finish".into());}
            for (field,target) in [("base",&mut panel_base[i]),("grain",&mut panel_grain[i])]{
                let spec:[usize;4]=serde_json::from_value(entry[field].clone()).map_err(|_|"Invalid panel metal image")?;
                let [offset,w,h,_]=spec;
                if w==0||h==0||w>2048||h>1024||offset.checked_add(w*h).is_none_or(|n|n>pixels.len()/4){return Err("Invalid panel metal bounds".into());}
                let address=start.checked_add(offset).ok_or("Panel metal address overflow")?;
                if address>u32::MAX as usize||address as f32 as usize!=address{return Err("Panel metal address is not exact".into());}
                *target=[address as f32,w as f32,h as f32,0.];
            }
        }
        data.extend_from_slice(&pixels);
        let gem_dir=root.join("Art/AudioWorkstation/CardinalThemes/Baked/Emerald");
        let manifest:Value=serde_json::from_slice(&read(&gem_dir.join("manifest.json"),1024*1024)?).map_err(|e|e.to_string())?;
        let source=read(&gem_dir.join("images.rgba8"),64*1024*1024)?;
        let mut gem_surface=[[0.;4];3];
        for (i,aspect) in [0.25,1.0,4.0].iter().enumerate(){
            let e=manifest["entries"].as_array().ok_or("Gem surface entries")?.iter().find(|e|e["key"]=="panel:panel_top" && e["aspect"].as_f64()==Some(*aspect)).ok_or("Gem surface aspect")?;
            let offset=e["offset"].as_u64().ok_or("Gem offset")? as usize;let edge=e["edge"].as_u64().ok_or("Gem edge")? as usize;let stride=e["stride"].as_u64().ok_or("Gem stride")? as usize;
            if edge==0 || offset.checked_add((edge-1)*stride+edge).is_none_or(|v|v>source.len()/4){return Err("Invalid gem surface bounds".into());}
            gem_surface[i]=[(base+data.len()/4)as f32,edge as f32,edge as f32,0.];
            for y in 0..edge {data.extend_from_slice(&source[(offset+y*stride)*4..(offset+y*stride+edge)*4]);}
        }
        let dir=root.join("Art/AudioWorkstation/Baked/PanelMaterialPairs");
        let manifest:Value=serde_json::from_slice(&read(&dir.join("manifest.json"),1024*1024)?).map_err(|e|e.to_string())?;
        let pair_pixels=read(&dir.join("images.rgba8"),64*1024*1024)?;
        let pair_base=base+data.len()/4;let mut pairs=Vec::new();
        for e in manifest["entries"].as_array().ok_or("Material pair entries")? {
          let offset=e["offset"].as_u64().ok_or("Pair offset")? as usize;let w=e["width"].as_u64().ok_or("Pair width")? as usize;let h=e["height"].as_u64().ok_or("Pair height")? as usize;
          if w==0||h==0||offset.checked_add(w*h).is_none_or(|v|v>pair_pixels.len()/4){return Err("Invalid material pair bounds".into());}
          pairs.push((e["geometry"].as_str().ok_or("Pair geometry")?.into(),e["material"].as_str().ok_or("Pair material")?.into(),e["aspect"].as_f64().ok_or("Pair aspect")? as f32,[(pair_base+offset)as f32,w as f32,h as f32,0.]));
        }
        data.extend_from_slice(&pair_pixels);
        Ok((Self{pairs,gem_surface,images,panel_base,panel_grain,perforation,liquid:liquid_images[0],ink_response:liquid_images[1]},data))
    }
    /// Finish selection changes immutable images only, never source audio.
    pub fn finish(&self,selector:f32)->([f32;4],[f32;4],f32){
        if selector>=3.5{(self.images[0],self.perforation,4.)}
        else if selector>=1.5{(self.liquid,self.ink_response,if selector>=2.5{3.}else{2.})}
        else{(self.images[usize::from(selector>0.5)],self.perforation,0.)}
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn aluminum_clip_art_has_two_distinct_top_only_perforated_finishes() {
        let (bank,data)=Bank::load(Path::new(env!("CARGO_MANIFEST_DIR")),0).unwrap();
        assert_ne!(bank.images[0][0],bank.images[1][0]);
        for image in bank.images {
            let [offset,w,h,_]=image;let (offset,w,h)=(offset as usize,w as usize,h as usize);
            let alpha=|x:usize,y:usize|data[(offset+y*w+x)*4+3];
            let holes=(w/50..w-w/50).filter(|&x|alpha(x,h/12)<64).count();
            assert!(holes>w/10,"top perforations absent");
            assert!((w/50..w-w/50).all(|x|alpha(x,h*9/10)>200),"unexpected bottom perforations");
        }
        // The repeated mask has a single hole and joins on opaque material.
        // RGB under the holes must remain continuous when sampled separately.
        let [start,span,_,_]=bank.perforation;
        let [offset,width,_,_]=bank.images[0];
        let (offset,width)=(offset as usize,width as usize);
        let (left,right)=((start*width as f32)as usize,((start+span)*width as f32)as usize);
        let alpha=|x:usize|data[(offset+24*width+x)*4+3];
        assert_eq!(alpha(left),255);assert_eq!(alpha(right),255);
        let mut runs=0;let mut inside=false;
        for x in left..right {let hole=alpha(x)<64;if hole&&!inside{runs+=1;}inside=hole;}
        assert_eq!(runs,1,"a repeat must contain exactly one perforation");
        let color=|x:usize|data[(offset+24*width+x)*4] as i16;
        let max_jump=(12..width-12).map(|x|(color(x+1)-color(x)).abs()).max().unwrap();
        assert!(max_jump<32,"transparent holes left discontinuities in the continuous rail color: {max_jump}");
        let a=bank.images[0][0]as usize;let b=bank.images[1][0]as usize;
        let center=144*1536+768;
        assert!(data[(a+center)*4]>data[(b+center)*4]+30,"silver must be brighter than black");
    }
    #[test] fn liquid_ink_has_a_solid_well_and_bounded_gloss_response(){
        let (bank,pixels)=Bank::load(Path::new(env!("CARGO_MANIFEST_DIR")),256).unwrap();
        assert_eq!(bank.finish(2.),(bank.liquid,bank.ink_response,2.));
        assert_eq!(bank.finish(0.).0,bank.images[0]);
        assert_eq!(bank.finish(1.).0,bank.images[1]);
        let alpha=|image:[f32;4],x:usize,y:usize|pixels[((image[0]as usize-256)+y*image[1]as usize+x)*4+3];
        assert_eq!(alpha(bank.liquid,0,0),0);
        assert_eq!(alpha(bank.liquid,768,144),255);
        assert_eq!(alpha(bank.ink_response,128,128),255);
        assert_eq!(alpha(bank.ink_response,0,0),0);
        let mask=|x:usize,y:usize|pixels[((bank.liquid[3]as usize-256)+y*bank.liquid[1]as usize+x)*4+3];
        assert_eq!(mask(768,144),255,"interior must recolor");
        assert_eq!(mask(768,12),0,"porcelain must not recolor");
    }
}
