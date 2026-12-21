//! Finite native captures using the production scene and vegetation shaders.
//! No device audio is started. Light controls are local to this diagnostic.
use super::Session;
use serde_json::{Value, json};
use std::path::Path;

fn grass(view: &Value) -> Result<crate::vegetation::packet::Packet, String> {
    use crate::vegetation::packet::{Packet, Scene};
    let mut scene = Scene::from_view(view)?;
    // Fully dark world. Grass must receive energy independently of the sun.
    scene.sun_color[..3].fill(0.);
    scene.ambient_color[..3].fill(0.);
    scene.options[0] = 0;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for row in 0..44 {
        for col in 0..90 {
            let z = -1.6 - row as f32 * 0.2;
            let x = (col as f32 - 45.) * 0.16 + 0.06 * (row % 2) as f32;
            let start = vertices.len() as u32;
            for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                vertices.push([
                    x + (u - 0.5) * 0.22,
                    -1.4 + v * 0.36,
                    z,
                    0.,
                    0.5,
                    0.8660254,
                    u,
                    v,
                    0.23,
                    0.54,
                    0.16,
                    9.,
                    0.25,
                    0.64,
                    0.9,
                    0.,
                ]);
            }
            indices.extend([0, 1, 2, 0, 2, 3].map(|v| start + v));
        }
    }
    Ok(Packet {
        origin: [0.; 3],
        revision: 1,
        vertices,
        indices,
        scene,
    })
}

pub(super) fn run(root: &Path, output: &Path, backend: &str) -> Result<(), String> {
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let entity = crate::base_entity::Entity::from_spec(
        1,
        &json!({"kind":"visual","shader":"planet_surface","vertices":[[-1.,-1.,0.,1.,1.,1.],[1.,-1.,0.,1.,1.,1.],[0.,1.,0.,1.,1.,1.]]}),
    )?;
    let mut session = Session::prepare(root, output, backend, &entity)?;
    session.environment("planet_surface");
    session.texture(&[1, 0, 0, 0, 1, 0, 0, 0, 255, 255, 255, 255])?;
    let mut vertices = Vec::new();
    for quad in [
        [
            [-12., -2., -8.],
            [12., -2., -8.],
            [12., 12., -8.],
            [-12., 12., -8.],
        ],
        [
            [-12., -2., -0.3],
            [12., -2., -0.3],
            [12., -2., -8.],
            [-12., -2., -8.],
        ],
    ] {
        for i in [0, 1, 2, 0, 2, 3] {
            let p = quad[i];
            vertices.push([p[0], p[1], p[2], 0.02, 0.025, 0.03]);
        }
    }
    let blocker = crate::audio::geometry::Snapshot::parse(
        &json!({"revision":1,"origin":[0,0,0],"triangles":[],
        "solids":[{"min":[-12,-12,-2.3],"max":[-0.8,12,-2.18]}]}),
    )?;
    let mut reports = vec![];
    let venue = crate::theatre::load(root)?;
    crate::theatre::lighting::preset(1);
    for (name, on, pitch) in [
        ("off", false, 0.),
        ("aim-level", true, 0.),
        ("aim-down", true, -0.35),
        ("partial-shadow", true, 0.),
        ("off-again", false, 0.),
        ("theatre-off", false, -0.5),
        ("theatre-on", true, -0.5),
        ("stage-off", false, -0.1),
        ("stage-on", true, -0.1),
        ("grass-off", false, -0.35),
        ("grass-on", true, -0.35),
    ] {
        let inside = name.starts_with("theatre") || name.starts_with("stage");
        let outdoors = name.starts_with("grass");
        let mut view = json!({"entity":1,"position":[0,0,0],"yaw":0.,"pitch":pitch,"aspect":1.5,"two_sided":true,
            "day_night":{"fraction":0.},"phone":{"equipped":true,"flashlight_on":on}});
        let triangles = if inside {
            let eye = if name.starts_with("stage") {
                [0., 4., 13.]
            } else {
                [0., 2.2, -3.]
            };
            view["position"] = json!(eye);
            view["table_eye"] = json!(eye);
            view["yaw"] = json!(std::f64::consts::PI);
            view["stage_lighting"] = serde_json::to_value([[0.; 4]; 6]).unwrap();
            crate::base_system::layer_four::appearance_system::theatre_mesh(
                [0.; 3],
                &venue.vertices,
                &view,
            )?
        } else if outdoors {
            Vec::new()
        } else {
            crate::base_system::layer_four::appearance_system::projection::project(&vertices, &view)
        };
        let geometry: Option<&dyn crate::audio::geometry::Geometry> = if name == "partial-shadow" {
            Some(&blocker)
        } else if inside {
            Some(&venue)
        } else {
            None
        };
        let start = std::time::Instant::now();
        crate::phone::flashlight::prepare(&mut view, triangles.len(), geometry)?;
        let micros = start.elapsed().as_micros();
        session.set_batch(&triangles)?;
        session.set_water_numeric(root, &[], &view, &triangles)?;
        session.set_vegetation(root, if outdoors { Some(grass(&view)?) } else { None })?;
        session.capture_next();
        let frame = session.pump(true, true)?;
        std::fs::copy(
            output.join(format!("triangle-{backend}.ppm")),
            output.join(format!("{name}.ppm")),
        )
        .map_err(|e| e.to_string())?;
        view.as_object_mut().unwrap().remove("phone_light_frame");
        reports.push(
            json!({"name":name,"original_triangles":triangles.len(),"lit_triangles":triangles.len(),
            "cpu_microseconds":micros,"frame":frame,"view":view}),
        );
    }
    session.finish()?;
    std::fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&reports).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
