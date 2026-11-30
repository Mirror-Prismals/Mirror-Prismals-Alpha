use super::*;
use crate::audio::{add,sub,unit};
#[test]
fn monastery_registered_input_burn_and_cleanup(){
 let root=Path::new(env!("CARGO_MANIFEST_DIR"));let fixture=std::env::temp_dir().join(format!("wormwood-monastery-{}",std::process::id()));
 let _=fs::remove_dir_all(&fixture);for dir in ["BaseSystem","Systems","Procedures","output"]{fs::create_dir_all(fixture.join(dir)).unwrap();}
 let names=["ApplicationSystem","MonasterySystem","AudicleSystem"];let mut catalog=read(root,"Procedures/functionregistry.json").unwrap();catalog["systems"].as_object_mut().unwrap().retain(|n,_|names.contains(&n.as_str()));
 let mut registry=serde_json::Map::new();for name in names {registry.insert(name.into(),json!(true));let contract=if name=="ApplicationSystem"{json!({"system":name,"layer":5,"functions":{"Run":{"calls":["MonasterySystem.Input","MonasterySystem.Snapshot","MonasterySystem.Close"]}},"init_steps":[]})}else{read(root,&format!("Systems/{name}.json")).unwrap()};fs::write(fixture.join(format!("Systems/{name}.json")),serde_json::to_vec(&contract).unwrap()).unwrap();}
 fs::write(fixture.join("BaseSystem/registry.json"),serde_json::to_vec(&registry).unwrap()).unwrap();
 fs::write(fixture.join("BaseSystem/circuit_breaker.json"),br#"{"halt_execution":false}"#).unwrap();
 fs::write(fixture.join("Procedures/functionregistry.json"),serde_json::to_vec(&catalog).unwrap()).unwrap();
 fs::write(fixture.join("Procedures/systems.json"),serde_json::to_vec(&json!({"systems_order":names.map(|n|format!("{n}.json"))})).unwrap()).unwrap();
 let mut h=Host::load_paths(&fixture,&fixture.join("output")).unwrap();
 let site=crate::theatre::monastery::Site{center:[130.,0.,-470.],road:[205.,0.,-470.]};let mut venue=crate::theatre::load(root).unwrap();venue.monastery=Some(site);h.theatre.venue=Some(std::sync::Arc::new(venue));
 h.stack.push((700,"ApplicationSystem.Run".into()));
 let eye=add(site.incense(),[0.,0.4,0.65]);let req=|p,held,blocked|json!({"view":{"position":eye,"forward":unit(sub(p,eye))},"window":{"flight":{"phone":{"interact":held}}},"blocked":blocked});
 let picked=h.invoke("MonasterySystem.Input",req(site.lighter(),true,false)).unwrap();assert_eq!(picked["lighter_held"],true);
 h.invoke("MonasterySystem.Input",req(site.incense(),false,false)).unwrap();
 let tip=add(site.incense(),[0.,0.14,0.]);h.invoke("MonasterySystem.Input",req(tip,true,false)).unwrap();
 h.monastery.set_elapsed(2.1);let lit=h.invoke("MonasterySystem.Input",req(tip,true,false)).unwrap();assert_eq!(lit["burning"],true);
 h.monastery.set_elapsed(902.1);let half=h.invoke("MonasterySystem.Input",req(tip,false,true)).unwrap();assert!((half["remaining_length_m"].as_f64().unwrap()-0.07).abs()<0.001);assert_eq!(half["consumed_interact"],false);
 h.monastery.set_elapsed(1810.);let end=h.invoke("MonasterySystem.Input",req(tip,false,true)).unwrap();assert_eq!(end["spent"],true);assert_eq!(end["burning"],false);
 h.invoke("MonasterySystem.Close",Value::Null).unwrap();h.invoke("MonasterySystem.Close",Value::Null).unwrap();assert_eq!(h.invoke("MonasterySystem.Snapshot",Value::Null).unwrap()["lighter_held"],false);
 fs::remove_dir_all(fixture).unwrap();
}
