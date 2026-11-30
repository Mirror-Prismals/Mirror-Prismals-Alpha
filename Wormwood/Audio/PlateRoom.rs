//! Airborne propagation of two physical plate radiation points. The existing
//! bounded listener ray solver supplies room reflection/transmission estimates;
//! plate bending itself is evaluated independently in `plate` on the producer.
//! Each sampled patch is a monopole approximation; fluid loading, full-sheet
//! phase cancellation and two-sided dipole radiation are not solved here.
use super::{acoustic::{self, Listener, Source}, geometry::Geometry, line_array::{Routes, Voice}, *};

#[derive(Clone, Copy, Default)]
pub(crate) struct RoutesPair {
    pub listener: Routes,
    pub microphone: Routes,
}
pub(crate) fn valid(routes: &Routes) -> bool {
    routes.count <= 4 && routes.voices[..routes.count].iter().all(|v|
        v.bus < 2 && v.delay.is_finite() && (0. ..=2.6).contains(&v.delay)
        && v.bands.iter().chain([&v.left,&v.right]).all(|x|x.is_finite() && *x>=0. && *x<=4.))
}

pub(crate) fn routes<G: Geometry>(state: &mut acoustic::State, geometry: &G,
    listener: Listener, sources: [V;2], time: f64, microphone: bool,
) -> Result<Routes, String> {
    let sources = sources.map(|position| Source { id:0, channel:0, position });
    let sources = [Source{id:0x504c4154, channel:0, ..sources[0]}, Source{id:0x504c4155, channel:1, ..sources[1]}];
    // Same twenty-ray/six-bounce estimator and six-step budget as ambient sound.
    state.advance(geometry, listener, &sources, time, 1.)?;
    let mut routes = Routes::default();
    let right = unit(cross(listener.forward, listener.up));
    for (i, source) in sources.iter().enumerate() {
        let delta = sub(source.position, listener.position);
        let distance = length(delta);
        if distance >= 180. { continue; }
        let direction = unit(delta);
        let visible = distance < 0.04 || geometry.trace(source.position, mul(direction,-1.), (distance-0.02).max(0.)).is_none();
        let response = state.responses.get(&source.id);
        let transmission = if visible {1.} else {response.map_or(0., |r|r.pre_falloff * 0.2)};
        let receiver = if microphone {0.5*(1.+dot(direction,unit(listener.forward))).clamp(0.,2.)} else {1.};
        // Each velocity probe approximates a radiating patch. Half weighting
        // avoids doubling a perfectly correlated sheet's radiated amplitude.
        let gain = (0.5 * receiver * transmission / distance.max(1.)) as f32;
        let pan = if microphone {0.} else {dot(direction,right).clamp(-1.,1.) as f32};
        let (left,right) = if microphone {(0.5,0.5)} else {((0.5*(1.-pan)).sqrt(),(0.5*(1.+pan)).sqrt())};
        let air = (-(distance / 180.)).exp() as f32;
        let mut direct=Voice::default();
        direct.bus=i;direct.delay=(distance/343.) as f32;direct.left=left;direct.right=right;direct.bands=[gain,gain*air,gain*air*air];
        routes.voices[i]=direct;
        // A delayed room arrival remains distinct from the dispersive plate tail.
        // This is the existing stochastic echo estimate, not a wave solver for air.
        if let Some(response)=response {
            let echo=(0.5*response.echo_gain*response.pre_falloff / distance.max(1.)) as f32;
            let echo_direction=unit(response.direction);
            let pickup=if microphone {0.5*(1.+dot(echo_direction,unit(listener.forward))).clamp(0.,2.) as f32}else{1.};
            let mut reflected=Voice::default();
            reflected.bus=i;reflected.delay=(distance/343.+response.echo_delay).min(2.6) as f32;reflected.left=left;reflected.right=right;reflected.bands=[echo*pickup,echo*pickup*air*0.8,echo*pickup*air*air*0.5];
            routes.voices[i+2]=reflected;
        }
    }
    routes.count=4;
    Ok(routes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::geometry::Snapshot;
    #[test]
    fn plate_air_routes_keep_propagation_time_and_microphone_direction() {
        let geometry=Snapshot::default();
        let listener=Listener{position:[0.;3],forward:[0.,0.,1.],up:[0.,1.,0.]};
        let sources=[[-0.4,0.,3.43],[0.4,0.,3.43]];
        let front=routes(&mut acoustic::State::default(),&geometry,listener,sources,0.,true).unwrap();
        assert!(valid(&front));
        assert!(front.voices[0].delay>0.01);
        assert!(front.voices[0].bands[0]>0.1);
        let back=routes(&mut acoustic::State::default(),&geometry,Listener{forward:[0.,0.,-1.],..listener},sources,0.,true).unwrap();
        assert!(back.voices[0].bands[0]<front.voices[0].bands[0]*0.01);
    }
    #[test]
    fn plate_air_wall_blocks_direct_arrival_before_ray_estimate() {
        let geometry=Snapshot::parse(&serde_json::json!({"revision":1,"origin":[0.,0.,0.],"triangles":[],"solids":[{"min":[-4.,-4.,1.],"max":[4.,4.,2.]}]})).unwrap();
        let listener=Listener{position:[0.;3],forward:[0.,0.,1.],up:[0.,1.,0.]};
        let r=routes(&mut acoustic::State::default(),&geometry,listener,[[0.,0.,3.],[0.2,0.,3.]],0.,true).unwrap();
        assert!(r.voices[0].bands[0]<0.01);
        assert!(valid(&r));
    }
}
