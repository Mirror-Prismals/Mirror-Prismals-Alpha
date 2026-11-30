#[cfg(test)]mod tests {
 use super::*;
 #[test]fn monastery_small_props_preserve_precision_at_planet_scale(){
  let state=State::default();
  let view=|y|json!({"position":[0.,y,0.],"forward":[0.,0.,-1.],"right":[1.,0.,0.],"up":[0.,1.,0.],"yaw":0.,"pitch":0.,"aspect":1.5,"two_sided":true});
  let local=geometry(&state,[0.,-0.1,-0.5],[0.24,-0.1,-0.5],&view(0.),0.).unwrap();
  let world=geometry(&state,[0.,6_371_000.-0.1,-0.5],[0.24,6_371_000.-0.1,-0.5],&view(6_371_000.),0.).unwrap();
  assert_eq!(local.len(),world.len());assert!(local.len()>=24);
  for (a,b) in local.iter().flatten().zip(world.iter().flatten()){assert!((a-b).abs()<0.00001,"planetary precision changed small prop: {a} != {b}");}
 }
 #[test]fn monastery_smoke_is_bounded_and_stops(){
  let mut state=State::default();state.lit=Some(0.);
  let v=json!({"position":[0.,0.,1.],"forward":[0.,0.,-1.],"right":[1.,0.,0.],"up":[0.,1.,0.],"yaw":0.,"pitch":0.,"aspect":1.5,"two_sided":true});
  let count=|s:&State,t|geometry(s,[0.;3],[0.24,0.,0.],&v,t).unwrap().iter().filter(|r|r[15]==121.).count();
  assert!(count(&state,10.)>0);assert!(count(&state,1000.)<=48);
  state.lit=None;state.spent=true;state.smoke_end=Some(1805.);assert!(count(&state,1801.)>0);assert_eq!(count(&state,1806.),0);
 }
}
