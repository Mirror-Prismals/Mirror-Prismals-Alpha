// Included inside Host::tests; uses the same public upload/document hooks as UI.
#[test]
fn capture_history_disabled_rejects_listener_and_recall_hooks(){
 let mut host=traced_host();
 for hook in ["EnvironmentAudioSystem.Retrospective","WorkstationDataSystem.BeginRetrospectiveAudio","WorkstationDataSystem.InsertRetrospectiveMidi"] {
  assert!(host.invoke(hook,json!({"action":"listeners"})).unwrap_err().contains("Capture history is unavailable"));
 }
}
#[test]
#[ignore = "Retained for when capture history is re-enabled"]
fn capture_history_long_recall_preserves_independent_sources_and_is_atomic(){
 std::thread::Builder::new().stack_size(16*1024*1024).spawn(||{
  use crate::workstation::retrospective_runtime::Service;
  let mut host=traced_host();let mut service=Service::default();service.inputs=vec!["Mic 1".into(),"Mic 2".into()];
  host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"history","name":"History","kind":"audio"})).unwrap();
  service.command(&mut host,&json!({"action":"configure_listeners","seconds":1200,"inputs":[1],"matrix":[0,2]}),8000,0,false).unwrap();
  for first in (0..248000usize).step_by(4000){service.observe(&json!({"sample_rate":8000,"frames":4000,"capture_start_frame":first,"timeline_start_frame":0,"playing":false,"recording":false,"capture_epoch":first/4000,"live_inputs":{"physical":[vec![0.1;4000],vec![0.5;4000]]},"player_audio":[vec![0.;4000],vec![0.;4000]],"matrix_audio":[vec![0.2;4000],vec![0.;4000],vec![0.75;4000],vec![0.;4000]],"midi_events":[]})).unwrap();}
  for (kind,index,value) in [("input",1,0.5),("matrix",0,0.2),("matrix",2,0.75)]{let data=service.command(&mut host,&json!({"action":"read_listener","kind":kind,"index":index,"first_frame":0,"end_frame":4}),8000,0,false).unwrap();for sample in data["samples"].as_array().unwrap(){assert!((sample.as_f64().unwrap()-value).abs()<1e-6);}}
  let before=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();
  service.command(&mut host,&json!({"action":"recall_listener","selected":"matrix:2","track":"history"}),16000,16000,false).unwrap();
  assert_eq!(host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["clips"],before["clips"]);
  let mut completion=Value::Null;for _ in 0..20{let status=service.command(&mut host,&json!({"action":"listeners","selected":"matrix:2"}),16000,16000,false).unwrap();assert!(status["error"].is_null(),"{status}");if status["completion"].is_object(){completion=status["completion"].clone();break;}}
  assert!(completion.is_object());let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();assert_eq!(snapshot["clips"][0]["duration_seconds"],31.);assert_eq!(snapshot["clips"][0]["start_seconds"],1.);assert_eq!(snapshot["sources"][0]["frames"],496000);assert_eq!(snapshot["sources"][0]["channels"],1);
  let rendered=host.invoke("WorkstationDataSystem.RenderRange",json!({"document_revision":snapshot["revision"],"sample_rate":16000,"start_frame":16000,"frames":4})).unwrap();assert!(rendered["lsffr"].as_array().unwrap().iter().all(|s|s.as_array().unwrap().iter().any(|v|v.as_f64().unwrap()>0.7)));
  service.command(&mut host,&json!({"action":"undo"}),16000,0,false).unwrap();assert_eq!(host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["clips"],before["clips"]);
  service.command(&mut host,&json!({"action":"redo"}),16000,0,false).unwrap();assert_eq!(host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["clips"],snapshot["clips"]);
  let _=fs::remove_file(&host.trace);
 }).unwrap().join().unwrap();
}
