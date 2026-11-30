//! Bounded town visitors; authored waterpark routes are the initial routines.
use crate::{
    audio::{V, add, dot, length, mul, sub, unit, vector},
    host::Host,
};
use serde_json::{Value, json};
const COUNT: usize = 3;
struct Visitor {
    name: &'static str,
    routine: &'static str,
    lines: [&'static str; 3],
    route: Vec<V>,
    segment: usize,
    position: V,
    speed: f64,
    wait: f64,
    dwell: f64,
    entity: u64,
    event: Value,
    line: usize,
}
#[derive(Default)]
pub(crate) struct State {
    visitors: Vec<Visitor>,
    held: bool,
    dialogue: Option<(usize, String, f64)>,
}
fn advance(v: &mut Visitor, dt: f64) {
    let mut remaining = dt;
    // At most one short edge per frame in current routes; bound future data too.
    for _ in 0..16 {
        if remaining <= 0. {
            break;
        }
        let waited = remaining.min(v.wait);
        v.wait -= waited;
        remaining -= waited;
        if remaining <= 0. {
            break;
        }
        let target = v.route[(v.segment + 1) % v.route.len()];
        let delta = sub(target, v.position);
        let distance = length(delta);
        let travel = distance / v.speed;
        if travel > remaining {
            v.position = add(v.position, mul(delta, v.speed * remaining / distance));
            break;
        }
        v.position = target;
        remaining -= travel;
        v.segment = (v.segment + 1) % v.route.len();
        v.wait = v.dwell;
    }
}
fn rectangle(min: V, max: V, y: f64, inset: f64) -> Vec<V> {
    vec![
        [min[0] + inset, y, min[2] + inset],
        [max[0] - inset, y, min[2] + inset],
        [max[0] - inset, y, max[2] - inset],
        [min[0] + inset, y, max[2] - inset],
    ]
}
impl State {
    fn configure(&mut self, host: &mut Host) -> Result<(), String> {
        if !self.visitors.is_empty() {
            return Ok(());
        }
        let Some(park) = host.theatre.venue.as_ref().and_then(|v| v.park.as_ref()) else {
            return Ok(());
        };
        if park.pools.len() < 7 {
            return Err("NPC waterpark requires the authored pools".into());
        }
        let origin = host.theatre.origin;
        let (a, b) = park.pools[2];
        let swimming = rectangle(a, b, b[1] + 0.40, 3.);
        let wading = vec![
            [a[0] + 5., b[1] + 0.55, a[2] + 6.],
            [b[0] - 5., b[1] + 0.55, a[2] + 6.],
        ];
        let (left, top) = park.pools[3];
        let (_, bottom) = park.pools[4];
        let river = rectangle(left, bottom, top[1] + 0.35, 3.);
        let definitions = [
            (
                "Nori",
                "pool laps",
                [0.2, 0.95, 1.],
                swimming,
                1.5,
                0.,
                [
                    "One more lap! I like the quiet end of this pool.",
                    "I'm practicing my turns. Want to count a lap?",
                    "I could spend all afternoon in this water.",
                ],
            ),
            (
                "Pip",
                "wade and rest",
                [1., 0.5, 0.15],
                wading,
                0.85,
                4.,
                [
                    "I'm taking it slowly. The water feels lovely.",
                    "A little walk, a little rest. That's my routine.",
                    "I'll try the slides another day.",
                ],
            ),
            (
                "Jun",
                "lazy river circuit",
                [0.85, 0.35, 1.],
                river,
                1.1,
                0.,
                [
                    "No hurry. The river always brings me back around.",
                    "This is my favorite way to explore the waterpark.",
                    "See you on the next loop!",
                ],
            ),
        ];
        let parent = host.active_audicle;
        for (name, routine, color, route, speed, dwell, lines) in definitions {
            host.active_audicle = parent;
            let route: Vec<V> = route.into_iter().map(|p| add(p, origin)).collect();
            let event = host.invoke("AudicleSystem.Create", Value::Null)?;
            host.active_audicle = event["audicle"].as_u64();
            // Keep partial ownership recorded so Close can recover after failure.
            self.visitors.push(Visitor {
                name,
                routine,
                lines,
                position: route[0],
                route,
                segment: 0,
                speed,
                wait: 0.,
                dwell,
                entity: 0,
                event: event.clone(),
                line: 0,
            });
            let entity = host.invoke(
                "EntitySystem.Create",
                crate::base_system::layer_four::npc_appearance::spec(color),
            )?["entity"]
                .as_u64()
                .ok_or("NPC Entity required")?;
            self.visitors.last_mut().unwrap().entity = entity;
            host.invoke("AudicleSystem.Ready", event.clone())?;
            host.invoke("AudicleSystem.Go", event)?;
        }
        Ok(())
    }
    fn close(&mut self, host: &mut Host) -> Result<(), String> {
        // Pop only after successful cleanup; retries can finish partial creation.
        while let Some(v) = self.visitors.last_mut() {
            host.active_audicle = v.event["audicle"].as_u64();
            if v.entity != 0 {
                host.invoke("EntitySystem.Remove", json!({"entity":v.entity}))?;
                v.entity = 0;
            }
            host.invoke("AudicleSystem.Cancel", v.event.clone())?;
            self.visitors.pop();
        }
        self.held = false;
        self.dialogue = None;
        Ok(())
    }
    pub(crate) fn dispatch(
        &mut self,
        host: &mut Host,
        hook: &str,
        input: &Value,
    ) -> Result<Value, String> {
        let parent = host.active_audicle;
        let result = self.dispatch_inner(host, hook, input);
        host.active_audicle = parent;
        result
    }
    fn dispatch_inner(
        &mut self,
        host: &mut Host,
        hook: &str,
        input: &Value,
    ) -> Result<Value, String> {
        match hook {
            "Close" => {
                self.close(host)?;
                Ok(Value::Null)
            }
            "Snapshot" => Ok(self.snapshot(None)),
            "Step" => {
                let dt = input["dt"]
                    .as_f64()
                    .filter(|n| n.is_finite() && (0. ..=0.25).contains(n))
                    .ok_or("bounded NPC dt required")?;
                let eye = vector(&input["position"])?;
                let forward = unit(vector(&input["forward"])?);
                let held = input["talk"] == true;
                let pressed = held && !self.held;
                self.held = held;
                if let Err(error) = self.configure(host) {
                    let _ = self.close(host);
                    return Err(error);
                }
                for v in &mut self.visitors {
                    advance(v, dt);
                }
                if let Some((_, _, remaining)) = &mut self.dialogue {
                    *remaining -= dt;
                }
                if self.dialogue.as_ref().is_some_and(|(_, _, t)| *t <= 0.) {
                    self.dialogue = None;
                }
                let target = self
                    .visitors
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| {
                        let delta = sub(v.position, eye);
                        let distance = length(delta);
                        (distance <= 4.5 && distance > 0.01 && dot(unit(delta), forward) > 0.82)
                            .then_some((i, distance))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i);
                if pressed {
                    if let Some(i) = target {
                        let v = &mut self.visitors[i];
                        self.dialogue = Some((i, format!("{}: {}", v.name, v.lines[v.line]), 7.));
                        v.line = (v.line + 1) % v.lines.len();
                    }
                }
                if self
                    .dialogue
                    .as_ref()
                    .is_some_and(|(i, _, _)| length(sub(self.visitors[*i].position, eye)) > 6.)
                {
                    self.dialogue = None;
                }
                Ok(self.snapshot(target))
            }
            _ => Err("unknown NPC hook".into()),
        }
    }
    fn snapshot(&self, target: Option<usize>) -> Value {
        let instances: Vec<_> = self
            .visitors
            .iter()
            .filter(|v| v.entity != 0)
            .map(|v| json!({"entity":v.entity,"origin":v.position,"npc":true}))
            .collect();
        let visitors:Vec<_>=self.visitors.iter().enumerate().map(|(i,v)|json!({"id":i+1,"name":v.name,"routine":v.routine,"position":v.position,"waiting":v.wait>0.})).collect();
        let caption = self
            .dialogue
            .as_ref()
            .map(|(_, line, _)| format!("NPC | {line} · T talk again"))
            .or_else(|| target.map(|i| format!("NPC | {} · T talk", self.visitors[i].name)));
        json!({"instances":instances,"visitors":visitors,"capacity":COUNT,"caption":caption})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn visitor() -> Visitor {
        Visitor {
            name: "Test",
            routine: "lap",
            lines: ["a", "b", "c"],
            route: vec![[0., 0., 0.], [2., 0., 0.]],
            segment: 0,
            position: [0.; 3],
            speed: 1.,
            wait: 0.,
            dwell: 1.,
            entity: 1,
            event: Value::Null,
            line: 0,
        }
    }
    #[test]
    fn route_loops_and_waits_without_teleporting() {
        let mut v = visitor();
        for _ in 0..8 {
            advance(&mut v, 0.25);
        }
        assert_eq!(v.position, [2., 0., 0.]);
        assert_eq!(v.wait, 1.);
        advance(&mut v, 0.25);
        assert_eq!(v.position, [2., 0., 0.]);
        for _ in 0..11 {
            advance(&mut v, 0.25);
        }
        assert_eq!(v.position, [0.; 3]);
        assert_eq!(v.segment, 0);
    }
    #[test]
    fn repeated_routines_remain_bounded_and_independent() {
        let mut fast = visitor();
        fast.dwell = 0.;
        fast.speed = 1.5;
        let mut resting = visitor();
        resting.dwell = 4.;
        resting.speed = 0.85;
        let mut diverged = false;
        for _ in 0..12000 {
            for v in [&mut fast, &mut resting] {
                let previous = v.position;
                advance(v, 0.25);
                assert!(v.position.iter().all(|x| x.is_finite()));
                assert!((0. ..=2.).contains(&v.position[0]));
                assert!(length(sub(v.position, previous)) <= v.speed * 0.25 + 1e-10);
            }
            diverged |= length(sub(fast.position, resting.position)) > 0.5;
        }
        assert!(diverged);
    }

    #[test]
    fn zero_time_preserves_routine() {
        let mut v = visitor();
        advance(&mut v, 0.);
        assert_eq!(v.position, [0.; 3]);
        assert_eq!(v.segment, 0);
    }
}
