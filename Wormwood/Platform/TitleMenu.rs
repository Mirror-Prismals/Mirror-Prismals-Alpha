//! Shared in-world title menu. Native adapters only deliver input and draw its frame.
use crate::pause_menu::{Frame, Input, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Visual {
    pub prismals: bool,
    pub seconds: f64,
    pub subtitle: String,
    pub entry: Option<String>,
    pub scope:Vec<Vec<[f64;2]>>,
}
pub(crate) struct Menu {
    heading: String,
    subtitle: String,
    labels: Vec<String>,
    entry: Option<String>,
    selected: usize,
    first: usize,
    choice: Option<usize>,
    cancelled: bool,
    prismals: bool,
    outline:Vec<Vec<[f64;2]>>,
    started: std::time::Instant,
}
impl Menu {
    pub(crate) fn from_value(v:&Value)->Option<Self> {
        let labels:Vec<String>=serde_json::from_value(v["labels"].clone()).ok()?;
        if labels.is_empty()||labels.len()>256||labels.iter().any(|s|s.len()>512||s.contains('\0')) {return None;}
        let heading=v["heading"].as_str()?.to_owned();
        let subtitle=v["subtitle"].as_str().unwrap_or("").to_owned();
        if heading.len()>256||subtitle.len()>512||v["entry"].as_str().is_some_and(|s|s.chars().count()>64){return None;}
        let outline:Vec<Vec<[f64;2]>>=serde_json::from_value(v["scope_paths"].clone()).unwrap_or_default();
        if outline.len()>32||outline.iter().map(Vec::len).sum::<usize>()>256||outline.iter().flatten().flatten().any(|n|!n.is_finite()){return None;}
        Some(Self{heading,subtitle,labels,entry:v["entry"].as_str().map(str::to_owned),selected:0,first:0,choice:None,cancelled:false,prismals:v["prismals"]==true,outline,started:std::time::Instant::now()})
    }
    fn rows(&self,size:[f64;2])->(f64,usize){
        let logo_h=((size[0]*0.65).min(700.)/4.2096).min(size[1]*0.20);
        let top=28.+logo_h+if self.prismals{65.}else{0.}+76.;
        let top=top+if self.entry.is_some(){58.}else{0.};
        (top,(((size[1]-top-64.)/48.).floor() as usize).clamp(1,12))
    }
    pub(crate) fn frame(&self,size:[f64;2])->Frame {
        let [w,h]=size;let (top,count)=self.rows(size);let width=500f64.min((w-48.).max(1.));
        let rows=self.labels.iter().enumerate().skip(self.first).take(count).map(|(i,label)|Row{label:label.clone(),action:i as u32,enabled:true,selected:i==self.selected,rect:[(w-width)*0.5,top+(i-self.first)as f64*48.,width,36.],control:None}).collect();
        let logo_w=(w*0.65).min(700.);let logo_h=(logo_w/4.2096).min(h*0.20);
        Frame{heading:self.heading.clone(),rows,clip:[0.,top,w,(h-top-40.).max(1.)],logo:[(w-logo_w)*0.5,28.,logo_w,logo_h],brand:[(w-logo_w)*0.5,logo_h+36.,logo_w,55.],title:[0.,top-64.-if self.entry.is_some(){58.}else{0.},w,30.],show_prismals:self.prismals,animation_seconds:self.started.elapsed().as_secs_f64(),help:String::new(),help_rect:[24.,top,w-48.,40.],footer:[0.,h-36.,w,24.],notice:String::new(),capturing_control:false,title_screen:Some(Visual{prismals:self.prismals,seconds:self.started.elapsed().as_secs_f64(),subtitle:self.subtitle.clone(),entry:self.entry.clone(),scope:if self.prismals{scope_paths([(w-logo_w)*0.5,logo_h+36.,logo_w,55.],self.started.elapsed().as_secs_f64(),&self.outline)}else{Vec::new()}})}
    }
    pub(crate) fn input(&mut self,event:Input,size:[f64;2]) {
        let (_,visible)=self.rows(size);
        match event {
            Input::Pointer{x,y}=>{
                if let Some((i,_))=self.frame(size).rows.iter().enumerate().find(|(_,r)|x>=r.rect[0]&&x<=r.rect[0]+r.rect[2]&&y>=r.rect[1]&&y<=r.rect[1]+r.rect[3]){self.choice=Some(self.first+i);}
            }
            Input::Scroll{delta} if delta.is_finite()=>{
                let limit=self.labels.len().saturating_sub(visible);
                self.first=(self.first as isize+if delta>0.{1}else if delta<0.{-1}else{0}).clamp(0,limit as isize)as usize;
                self.selected=self.selected.clamp(self.first,(self.first+visible-1).min(self.labels.len()-1));
            }
            Input::Text{text}=>{if let Some(entry)=&mut self.entry {for ch in text.chars().filter(|c|!c.is_control()){if entry.chars().count()<64 {entry.push(ch);}}}}
            Input::Key{key,modified,repeat}=>match key.as_str(){
                "escape"|"quit" if !repeat=>self.cancelled=true,
                "enter" if !repeat=>self.choice=Some(self.selected),
                "space" if !repeat&&self.entry.is_none()=>self.choice=Some(self.selected),
                "up"=>self.selected=self.selected.saturating_sub(1),
                "down"=>self.selected=(self.selected+1).min(self.labels.len()-1),
                "backspace" if !modified=>{if let Some(e)=&mut self.entry{e.pop();}},
                _=>{}
            }, _=>{}
        }
        if self.selected<self.first{self.first=self.selected;}
        if self.selected>=self.first+visible{self.first=self.selected+1-visible;}
    }
    pub(crate) fn packet(&mut self)->Value {
        json!({"active":true,"title_choice":self.choice.take(),"title_cancelled":std::mem::take(&mut self.cancelled),"title_text":self.entry})
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn title_choices_and_unicode_name_entry_share_one_model(){
        let mut m=Menu::from_value(&json!({"heading":"Name","labels":["Continue","Back"],"entry":"","prismals":false})).unwrap();
        m.input(Input::Text{text:"Café 🎹".into()},[960.,640.]);m.input(Input::Key{key:"enter".into(),modified:false,repeat:false},[960.,640.]);
        assert_eq!(m.packet()["title_choice"],0);assert_eq!(m.packet()["title_text"],"Café 🎹");assert!(m.packet()["title_choice"].is_null());
    }
    #[test]fn title_rows_stay_in_view_and_cancel_does_not_choose(){
        let labels:Vec<_>=(0..100).map(|i|format!("World {i}")).collect();let mut m=Menu::from_value(&json!({"heading":"Load","labels":labels})).unwrap();
        for _ in 0..90{m.input(Input::Key{key:"down".into(),modified:false,repeat:false},[640.,480.]);}
        assert!(m.frame([640.,480.]).rows.iter().any(|r|r.selected));m.input(Input::Key{key:"escape".into(),modified:false,repeat:false},[640.,480.]);assert_eq!(m.packet()["title_cancelled"],true);
    }
    #[test]fn title_scope_is_bounded_and_separate_from_base_branding(){
        let path:Vec<_>=(0..257).map(|n|[n as f64,0.]).collect();
        assert!(Menu::from_value(&json!({"heading":"","labels":["Play"],"scope_paths":[path]})).is_none());
        let m=Menu::from_value(&json!({"heading":"","labels":["Play"],"scope_paths":[[[0.,0.],[1.,1.]]],"prismals":false})).unwrap();
        assert!(m.frame([960.,600.]).title_screen.unwrap().scope.is_empty());
    }
}

/// Cardinal-style continuous phosphor strokes; these are display geometry only.
pub(crate) fn scope_paths(rect:[f64;4],seconds:f64,paths:&[Vec<[f64;2]>])->Vec<Vec<[f64;2]>>{
    if paths.len()>32 || paths.iter().map(Vec::len).sum::<usize>()>256 || paths.iter().any(|p|p.iter().flatten().any(|n|!n.is_finite())){return Vec::new();}
    let total=paths.iter().flatten().map(|p|p[0]).fold(1.,f64::max);
    let scale=(rect[2]/total).min(rect[3]/1.8);let left=rect[0]+(rect[2]-scale*total)*0.5;
    paths.iter().map(|points|{
        let mut path=Vec::new();
        for pair in points.windows(2){for i in 0..8{let t=i as f64/8.;let px=pair[0][0]*(1.-t)+pair[1][0]*t;let py=pair[0][1]*(1.-t)+pair[1][1]*t;
            path.push([left+px*scale+(py*7.+seconds*1.1).sin()*1.2,rect[1]+rect[3]*0.83-py*scale+(px*4.+seconds*1.7).sin()*1.1]);
        }}path
    }).collect()
}
