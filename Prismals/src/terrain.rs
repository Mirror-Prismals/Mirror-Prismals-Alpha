use crate::audio::*;
pub(crate) type Point=V;
pub(crate) const RADIUS:f64=6_371_000.;
pub(crate) fn height(p:V)->f64{crate::bridge::invoke("Mirror.TerrainHeight",serde_json::json!(p)).expect("terrain query").as_f64().expect("terrain height")}
pub(crate) mod nightworld{pub fn active(p:[f64;3])->bool{p[1]<0.}}
pub(crate) mod regions{
 pub const TOWN_X:f64=125.;pub const TOWN_Z:f64=-125.;pub const EAST_CITY:f64=24500.;pub const WEST_CITY:f64=-11000.;pub const ICE_CITY_NORTH:f64=43000.;pub const JUNGLE_CITY_SOUTH:f64=257000.;
 pub fn southern_normal(east:f64,south:f64)->[f64;3]{let longitude=(east+TOWN_X)/super::RADIUS;let latitude=(south+TOWN_Z)/super::RADIUS;[latitude.cos()*longitude.sin(),latitude.cos()*longitude.cos(),latitude.sin()]}
}
