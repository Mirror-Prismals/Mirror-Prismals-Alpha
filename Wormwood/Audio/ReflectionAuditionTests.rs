//! Deterministic synthetic-clap listening fixtures through production ray and
//! reflected-sound DSP. These are offline renders, not a native-device capture.
use super::{
    V, acoustic::{self, Listener, Source}, dsp,
    geometry::Snapshot, reflection_dsp::{self, Route},
    reflection_routing::{self, Emitter},
    reflections::Prepared,
};
use serde_json::json;
use std::{io::Write, path::Path};
const RATE:u32=48_000;

fn enclosure(min:V,max:V,material:&str)->Snapshot {
    let points:[V;8]=std::array::from_fn(|i|std::array::from_fn(|axis|if i&(1<<axis)==0{min[axis]}else{max[axis]}));
    let mut triangles=Vec::new();
    for face in [[0,4,6,2],[1,3,7,5],[0,1,5,4],[2,6,7,3],[0,2,3,1],[4,5,7,6]] {
        for indices in [[0,1,2],[0,2,3]] {triangles.push(indices.map(|i|points[face[i]]));}
    }
    Snapshot::parse(&json!({"revision":1,"origin":[0.,0.,0.],"triangles":triangles,
        "triangle_materials":vec![material;triangles.len()],"solids":[]})).unwrap()
}
fn dry_route(geometry:&Snapshot,source:V,listener:V)->dsp::Route {
    let receiver=Listener{position:listener,forward:[0.,0.,1.],up:[0.,1.,0.]};
    let sources=[Source{id:1,position:source,channel:0}];
    let mut state=acoustic::State::default();
    for frame in 0..100 {
        state.advance(geometry,receiver,&sources,frame as f64*0.016,1.).unwrap();
        if state.version>0&&!state.batch_active(){break;}
    }
    let mut response=*state.responses.get(&1).unwrap();
    acoustic::head_response(&mut response,receiver,RATE as f64);
    dsp::Route::from_response(&response,1.)
}
fn wet_route(geometry:&Snapshot,source:V,listener:V)->Route {
    let prepared=Prepared::new(geometry);
    let receiver = Listener { position: listener, forward: [0.,0.,1.], up: [0.,1.,0.] };
    let route = reflection_routing::prepare(&prepared, geometry, receiver,
        &[Emitter::omni(source, 0, 1.)], false).routes[0];
    assert!(reflection_dsp::valid(&route));route
}
fn synthetic_claps()->Vec<f32> {
    let mut input=vec![0.;RATE as usize*6];let mut seed=0x7298fe31u32;
    for onset in [0.25,1.5] {
        for i in 0..(RATE as usize/40) {
            seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;
            let noise=(seed as f64/u32::MAX as f64*2.-1.) as f32;
            let t=i as f32/RATE as f32;
            input[(onset*RATE as f64) as usize+i]=0.14*noise*(-420.*t).exp();
        }
    }
    input
}
fn render(input:&[f32],dry:dsp::Route,wet:Route)->Vec<[f32;2]> {
    let mut dry_mixer=dsp::Mixer::new(RATE).unwrap();
    let mut wet_mixer=reflection_dsp::Mixer::new(RATE,1).unwrap();
    let mut dry_routes=[dsp::Route::default();17];dry_routes[0]=dry;
    input.iter().map(|sample|{
        let mut inputs=[0.;17];inputs[0]=*sample;
        let direct=dry_mixer.frame(&inputs,&dry_routes);
        let reflected=wet_mixer.frame(&[*sample],&[wet],[1.,0.,0.],false);
        std::array::from_fn(|i|(direct[i]+reflected[i])*0.45)
    }).collect()
}
fn write_wav(path:&Path,samples:&[[f32;2]]) {
    assert!(samples.iter().flatten().all(|v|v.is_finite()&&v.abs()<0.999),"fixed audition gain must avoid clipping");
    let bytes=(samples.len()*4) as u32;
    let mut f=std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();f.write_all(&(36+bytes).to_le_bytes()).unwrap();f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();f.write_all(&1u16.to_le_bytes()).unwrap();f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&RATE.to_le_bytes()).unwrap();f.write_all(&(RATE*4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();f.write_all(&16u16.to_le_bytes()).unwrap();f.write_all(b"data").unwrap();f.write_all(&bytes.to_le_bytes()).unwrap();
    for sample in samples.iter().flatten(){f.write_all(&((*sample*32767.).round() as i16).to_le_bytes()).unwrap();}
}
#[test]
fn additive_reflection_arrives_after_direct_and_disabled_wet_preserves_dry() {
    let g=enclosure([-5.,-3.,-6.],[5.,3.,6.],"stone");let source=[-1.,0.,0.];let listener=[1.,0.,0.];
    let route=wet_route(&g,source,listener);assert!(route.count>0);
    let first=route.taps[0].delay_seconds;assert!(first>2./343.);
    let mut mixer=reflection_dsp::Mixer::new(RATE,1).unwrap();let impulse=RATE as usize/10;
    let mut audible=false;
    for i in 0..impulse+RATE as usize/2 {
        let x=if i==impulse{0.5}else{0.};let wet=mixer.frame(&[x],&[route],[1.,0.,0.],false);
        if i<impulse+(first*RATE as f32).floor() as usize {assert_eq!(wet,[0.;2]);}
        audible|=wet.iter().any(|v|v.abs()>1e-7);
    }
    assert!(audible);
    let dry=dry_route(&g,source,listener);let mut routes=[dsp::Route::default();17];routes[0]=dry;
    let mut baseline=dsp::Mixer::new(RATE).unwrap();let mut combined=dsp::Mixer::new(RATE).unwrap();let mut disabled=reflection_dsp::Mixer::new(RATE,1).unwrap();
    for i in 0..8192 {
        let mut input=[0.;17];input[0]=((i as f32*0.31).sin())*0.1;
        let a=baseline.frame(&input,&routes);let b=combined.frame(&input,&routes);
        let wet=disabled.frame(&[input[0]],&[Route::default()],[1.,0.,0.],false);
        for channel in 0..2 {assert_eq!(a[channel].to_bits(),(b[channel]+wet[channel]).to_bits());}
    }
}
#[test]
fn enclosed_room_impulse_ends_after_the_last_path_for_player_and_microphone() {
    let room = enclosure([-5., -3., -6.], [5., 3., 6.], "stone");
    let prepared = Prepared::new(&room);
    let listener = Listener { position: [1., 0., 0.], forward: [-1., 0., 0.], up: [0., 1., 0.] };
    let sources = [Emitter::omni([-1., 0., 0.], 0, 1.)];
    for mono in [false, true] {
        let snapshot = reflection_routing::prepare(&prepared, &room, listener, &sources, mono);
        let route = &snapshot.routes[0];
        assert!(route.active && route.count > 1);
        let last = route.taps[..route.count].iter()
            .map(|tap| (tap.delay_seconds * RATE as f32).ceil() as usize).max().unwrap();
        let mut mixer = reflection_dsp::Mixer::new(RATE, 1).unwrap();
        let impulse = RATE as usize / 10;
        // Allow the 120 Hz crossover to settle below the DSP zero threshold.
        // A recirculating room response would still be audible in this enclosure.
        let end = impulse + last + RATE as usize / 12;
        let mut heard = false;
        for frame in 0..end + RATE as usize / 2 {
            let x = if frame == impulse { 0.5 } else { 0. };
            let y = mixer.frame(&[x], &snapshot.routes[..1], snapshot.right, mono);
            heard |= y.iter().any(|v| v.abs() > 1e-5);
            if frame >= end {
                assert_eq!(y, [0.; 2], "unexpected room tail at frame {frame}, mono={mono}");
            }
        }
        assert!(heard);
    }
}

#[test]
fn surface_material_changes_reflected_high_frequencies_without_changing_dry() {
    let stone=enclosure([-4.,-3.,-5.],[4.,3.,5.],"stone");
    let cloth=enclosure([-4.,-3.,-5.],[4.,3.,5.],"cloth");
    let source=[-1.,0.,0.];let listener=[1.,0.,0.];
    let a=wet_route(&stone,source,listener);let b=wet_route(&cloth,source,listener);
    let high_energy=|r:&Route|r.taps[..r.count].iter().map(|t|t.bands[2]*t.bands[2]).sum::<f32>();
    assert!(high_energy(&b)<high_energy(&a)*0.25);
    let a=dry_route(&stone,source,listener);let b=dry_route(&cloth,source,listener);
    assert_eq!(a.gain.to_bits(),b.gain.to_bits());assert_eq!(a.echo_seconds.to_bits(),b.echo_seconds.to_bits());assert_eq!(a.echo_gain.to_bits(),b.echo_gain.to_bits());
}
#[test]
#[ignore="offline synthetic-clap WAV listening fixtures; no native device"]
fn render_material_reflection_auditions() {
    let directory=Path::new(env!("CARGO_MANIFEST_DIR")).join("output/material-reflections-audition");std::fs::create_dir_all(&directory).unwrap();
    let input=synthetic_claps();
    let tunnel=enclosure([-2.5,0.,0.],[2.5,5.,60.],"stone");
    let source=[0.,1.6,20.];let listener=[0.,1.6,24.];
    let dry=dry_route(&tunnel,source,listener);let wet=wet_route(&tunnel,source,listener);
    write_wav(&directory.join("tunnel_clap_original.wav"),&render(&input,dry,Route::default()));
    write_wav(&directory.join("tunnel_clap_material.wav"),&render(&input,dry,wet));
    let stone=enclosure([-4.,0.,-5.],[4.,4.,5.],"stone");let cloth=enclosure([-4.,0.,-5.],[4.,4.,5.],"cloth");
    let source=[-1.,1.5,0.];let listener=[1.,1.5,0.];let dry=dry_route(&stone,source,listener);
    let stone_route=wet_route(&stone,source,listener);let cloth_route=wet_route(&cloth,source,listener);
    write_wav(&directory.join("room_stone.wav"),&render(&input,dry,stone_route));
    write_wav(&directory.join("room_cloth.wav"),&render(&input,dry,cloth_route));
    let metadata=json!({"source":"deterministic synthetic noise clap, not a real recording","sample_rate":RATE,"seconds":6,"fixed_output_gain":0.45,"normalization":"none; identical source, dry route and final gain in each comparison","geometry":"closed six-plane tunnel and room; finite triangle reflection patches","reflection_orders":[1,2],"tunnel_taps":wet.count,"room_stone_taps":stone_route.count,"room_cloth_taps":cloth_route.count,"limits":["Offline production solver/DSP exercise, not native-device capture or full-game performance evidence.","Acoustic material coefficients are approximate presets.","Only represented planar surfaces have image-source reflections.","Only first- and second-order material reflections are rendered."]});
    std::fs::write(directory.join("manifest.json"),serde_json::to_vec_pretty(&metadata).unwrap()).unwrap();
    println!("Auditions: {}",directory.display());
}
