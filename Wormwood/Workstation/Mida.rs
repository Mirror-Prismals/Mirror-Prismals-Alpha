//! Control-side Mida notation compiler. The result uses the ordinary MIDI
//! graph, so instrument routing, export and transport share one clock.
use serde_json::{Value,json};
pub(crate) const DEFAULT_SOURCE:&str="*C4~E4~G4 . . . | - - - -*";
const MAX_NOTES:usize=2048;
const MAX_TICKS:u32=262144;
#[derive(Clone)]
struct Note {pitch:u8,start:u32,length:u32}
#[derive(Default)]
struct Phrase {notes:Vec<Note>,ticks:u32}
impl Phrase {
    fn append(&mut self,other:&Self,offset:u32)->Result<(),String>{
        if self.notes.len()+other.notes.len()>MAX_NOTES{return Err("Mida exceeds 2048 notes".into());}
        if offset.checked_add(other.ticks).is_none_or(|n|n>MAX_TICKS){return Err("Mida exceeds 65536 quarter notes".into());}
        self.notes.extend(other.notes.iter().map(|n|Note{pitch:n.pitch,start:n.start+offset,length:n.length}));Ok(())
    }
}
struct Parser<'a>{source:&'a str,pos:usize,depth:usize}
impl Parser<'_>{
    fn error(&self,message:&str)->String{
        let prefix=&self.source[..self.pos];let line=prefix.bytes().filter(|c|*c==b'\n').count()+1;
        let column=prefix.rsplit('\n').next().unwrap_or("").chars().count()+1;
        format!("Mida {line}:{column}: {message}")
    }
    fn skip(&mut self){while let Some(c)=self.source[self.pos..].chars().next().filter(|c|c.is_whitespace()){self.pos+=c.len_utf8();}}
    fn consume(&mut self,text:&str)->bool{if self.source[self.pos..].starts_with(text){self.pos+=text.len();true}else{false}}
    fn sequence(&mut self,group:bool)->Result<Phrase,String>{
        self.depth+=1;if self.depth>32{return Err(self.error("groups are nested too deeply"));}
        let mut result=Phrase::default();
        loop{
            self.skip();if self.pos==self.source.len(){if group{return Err(self.error("expected '}'"));}break;}
            if self.source[self.pos..].starts_with('}') {if !group{return Err(self.error("unexpected '}'"));}self.pos+=1;break;}
            let mut part=self.factor()?;
            loop{self.skip();if !(self.consume("|||")||self.consume("~")){break;}
                let parallel=self.factor()?;part.append(&parallel,0)?;part.ticks=part.ticks.max(parallel.ticks);
            }
            result.append(&part,result.ticks)?;result.ticks+=part.ticks;
        }
        self.depth-=1;Ok(result)
    }
    fn factor(&mut self)->Result<Phrase,String>{
        self.skip();if self.consume("*"){return self.audicle();}
        if self.consume("{"){return self.sequence(true);}
        let begin=self.pos;while self.source.as_bytes().get(self.pos).is_some_and(u8::is_ascii_digit){self.pos+=1;}
        if self.pos>begin{
            let count=self.source[begin..self.pos].parse::<u32>().map_err(|_|self.error("repeat count is too large"))?;
            self.skip();if !self.consume("{"){return Err(self.error("repeat count must precede '{'"));}
            let body=self.sequence(true)?;let ticks=body.ticks.checked_mul(count).filter(|n|*n<=MAX_TICKS).ok_or_else(||self.error("loop is too long"))?;
            if body.notes.len().checked_mul(count as usize).is_none_or(|n|n>MAX_NOTES){return Err(self.error("loop exceeds 2048 notes"));}
            let mut result=Phrase::default();
            if body.ticks>0 {for i in 0..count{result.append(&body,i*body.ticks)?;}}
            result.ticks=ticks;return Ok(result);
        }
        Err(self.error("expected *notes*, a group, or a repeat count"))
    }
    fn audicle(&mut self)->Result<Phrase,String>{
        let begin=self.pos;let Some(end)=self.source[begin..].find('*') else{return Err(self.error("unclosed audicle"));};
        let body=&self.source[begin..begin+end];self.pos=begin+end+1;
        let mut result=Phrase::default();let mut held:Vec<usize>=Vec::new();
        for token in body.split(|c:char|c.is_whitespace()||c=='|').filter(|s|!s.is_empty()){
            if result.ticks==MAX_TICKS{return Err(self.error("audicle is too long"));}
            match token{
                "-"=>held.clear(),
                "."=>{for &i in &held{result.notes[i].length+=1;}},
                _=>{
                    held.clear();
                    for name in token.split('~'){
                        let pitch=pitch(name).ok_or_else(||self.error(&format!("invalid note '{name}'")))?;
                        if result.notes.len()==MAX_NOTES{return Err(self.error("audicle exceeds 2048 notes"));}
                        held.push(result.notes.len());result.notes.push(Note{pitch,start:result.ticks,length:1});
                    }
                }
            }
            result.ticks+=1;
        }
        Ok(result)
    }
}
fn pitch(name:&str)->Option<u8>{
    let b=name.as_bytes();let mut pc:i32=match b.first()?.to_ascii_uppercase(){b'C'=>0,b'D'=>2,b'E'=>4,b'F'=>5,b'G'=>7,b'A'=>9,b'B'=>11,_=>return None};
    let mut i=1;if let Some(c)=b.get(i){if *c==b'#'||*c==b'b'{pc+=if *c==b'#'{1}else{-1};i+=1;}}
    // Retain Cardinal's pitch-class wrap at accidental octave boundaries.
    pc=pc.rem_euclid(12);
    let octave=name.get(i..)?.parse::<i32>().ok()?;
    let n=octave.checked_add(1)?.checked_mul(12)?.checked_add(pc)?;
    u8::try_from(n).ok().filter(|n|*n<=127)
}
pub(crate) fn compile(source:&str)->Result<(f64,Vec<Value>),String>{
    if source.len()>65536{return Err("Mida source exceeds 64 KiB".into());}
    let mut phrase=Parser{source,pos:0,depth:0}.sequence(false)?;
    if phrase.ticks==0{return Err("Mida needs at least one note or rest tick".into());}
    phrase.notes.sort_by_key(|n|(n.start,n.pitch));
    Ok((phrase.ticks as f64/4.,phrase.notes.iter().enumerate().map(|(i,n)|json!({"id":format!("mida-{i}"),"quarter":n.start as f64/4.,"length_quarters":n.length as f64/4.,"pitch":n.pitch,"velocity":100./127.})).collect()))
}
/// The modal draft is compiled before publishing. Failed edits leave the last
/// playable revision intact and keep the user's text available for correction.
pub(crate) fn edit(host:&mut crate::host::Host,id:&str)->Result<(),String>{
    let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
    let original=snapshot["clips"].as_array().and_then(|v|v.iter().find(|c|c["id"]==id)).ok_or("Mida clip no longer exists")?.clone();
    let mut source=original["mida_source"].as_str().unwrap_or(DEFAULT_SOURCE).to_owned();let mut message=String::from("Notes: *C4~E4~G4 . . . | - - - -*\nRepeat: 4{*C4 D4 E4 F4*}   Parallel: {...} ~ {...}");
    loop{
        let reply=host.invoke("PluginConnectionSystem.Menu",json!({"text_entry":{"title":"Mida","value":source,"multiline":true,"message":message}}))?;
        if reply["cancelled"]==true{return Ok(());}
        source=reply["name"].as_str().ok_or("Mida editor returned no text")?.to_owned();
        if let Err(error)=compile(&source){message=error;continue;}
        let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        let current=fresh["clips"].as_array().and_then(|v|v.iter().find(|c|c["id"]==id)).ok_or("Mida clip no longer exists")?;
        if *current!=original{return Err("Mida clip changed while its editor was open; reopen it to edit the current revision".into());}
        let mut request=current.clone();request["mida_source"]=json!(source);request["document_revision"]=fresh["revision"].clone();request["undo_label"]=json!("Edit Mida");
        host.invoke("WorkstationDataSystem.PutClip",request)?;return Ok(());
    }
}
