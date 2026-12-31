use super::gcode::{Line, parse};
use super::*;

#[test]
fn cached_mesh_belongs_to_one_job_printer_and_palette() {
    let mut state = State::default();
    state.preferences.selected = Some("127.0.0.1:7125".into());
    let mut reading = json!({
        "source":"folder/one.GCODE","job":"12",
        "model":{"colours":"#102030"},
        "filament":{"extruder_map_table":[0,3,2,1],"filament_color_rgba":["FFFFFF","FFFFFF","FFFFFF","FF8040FF"]}
    });
    state.reading = Some(Ok(reading.clone()));
    let job = Job::current(&state).unwrap();
    assert_eq!(job.colors[0], [16, 32, 48]);
    assert_eq!(job.colors[1], [255, 128, 64]);
    let cache = Cache::default();
    let bounds = [[10., 15., 0.], [38., 63., 10.]];
    *cache.0.lock().unwrap() = Some(Entry::Ready(
        job.clone(),
        Rendered {
            bytes: vec![1, 2, 3],
            bounds,
        },
    ));
    reading["progress"] = json!(0.8);
    state.reading = Some(Ok(reading.clone()));
    assert_eq!(
        cache.response(&state),
        (200, "model/gltf-binary", vec![1, 2, 3])
    );
    assert_eq!(cache.preview(&state).unwrap().bounds, Some(bounds));
    assert_eq!(cache.preview(&state).unwrap().key, job.key());
    for change in [
        json!({"job":"13"}),
        json!({"source":"folder/two.gcode"}),
        json!({"model":{"colours":"#FF0000"}}),
    ] {
        let mut next = reading.clone();
        next.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        state.reading = Some(Ok(next));
        assert!(Job::current(&state).unwrap() != job);
    }
    state.reading = Some(Ok(reading));
    state.generation += 1;
    assert!(Job::current(&state).unwrap() != job);
    state.preferences.selected = None;
    assert_eq!(cache.response(&state).0, 404);
    assert!(cache.preview(&state).is_none());
}

#[test]
fn keeps_only_material_and_respects_position_and_extruder_modes() {
    let path = parse(
        b"G90\nM82\nG1 Z0.2 X2 Y3\nG92 E4\nG1 X6 E5\nG1 Y10 E4\nG1 E5\n\
        G91\nM83\nG1 Y3 E0.3\n;TYPE:Brim\nG1 X30 E1\n;TYPE:Support interface\nG1 X10 E1\n\
        ;TYPE:Outer wall\n;WIDTH:0.6\n;HEIGHT:0.12\nT2\nG92 X0 E0\nG1 X-3 E0.7\n",
    )
    .unwrap();
    assert_eq!(path.len(), 3);
    assert_eq!(path[0].a, [2., 3.]);
    assert_eq!(path[0].b, [6., 3.]);
    assert_eq!(path[1].b, [6., 13.]);
    assert_eq!(path[2].b, [-3., 13.]);
    assert_eq!(path[2].tool, 2);
    assert_eq!(path[2].width, 0.6);
    assert_eq!(path[2].height, 0.12);
}

#[test]
fn circular_walls_are_not_straight_chords() {
    let path = parse(b"M83\nG1 X0 Y0 Z0.2\nG3 X10 Y0 I5 J0 E1\nG2 X0 Y0 I-5 J0 E1\n").unwrap();
    assert!(path.len() >= 20);
    assert!(path.iter().any(|line| line.b[1] < -4.9));
    assert!(path.iter().all(|line| line.b[1] < 0.01));
    assert_eq!(path.last().unwrap().b, [0., 0.]);
}

#[test]
fn skips_priming_wipes_and_travel_arcs_but_tracks_their_endpoints() {
    let path = parse(
        b"M83\nG1 X0 Y0 Z0.2\nG1 X200 E1\n;LAYER_CHANGE\n;TYPE:Outer wall\n\
        EXCLUDE_OBJECT_START NAME=part\nG3 X5 Y2 Z0.4 I1 J0\nG1 X1 E0.2\n;WIPE_START\n\
        G1 X8 E0.4\n;WIPE_END\nG1 Y3 E1\nEXCLUDE_OBJECT_END NAME=part\nG1 X100 E3\n",
    )
    .unwrap();
    assert_eq!(path.len(), 2);
    assert_eq!(path[0].a, [5., 2.]);
    assert_eq!(path[0].z, 0.4);
    assert_eq!(path[1].a, [8., 2.]);
}

#[test]
fn no_model_for_empty_binary_or_unbounded_motion() {
    for data in [
        b"G1 X0 Y0\nG1 X4\n".as_slice(),
        b"G1 X0 Y0\0\nG1 X5 E1",
        b"G1 X0 Y0\nG1 X999999 E1",
        b"G1 X0 Y0\nG1 XNaN E1",
        b"PK\x03\x04",
    ] {
        assert!(parse(data).is_none());
    }
}

#[test]
fn surface_preserves_a_through_hole_and_both_materials() {
    let mut ring = Vec::new();
    for i in 1..=10 {
        for (a, b) in [
            ([0., 0.], [10., 0.]),
            ([10., 0.], [10., 10.]),
            ([10., 10.], [0., 10.]),
            ([0., 10.], [0., 0.]),
        ] {
            ring.push(Line {
                a,
                b,
                z: i as f32 * 0.2,
                width: 1.,
                height: 0.2,
                tool: u8::from(i > 5),
            });
        }
    }
    let mesh = surface::build(&ring).unwrap();
    assert!(mesh.positions.len() < 90000 && !mesh.positions.is_empty());
    assert!(mesh.triangles.len() <= 75000 && !mesh.triangles.is_empty());
    assert!(
        mesh.positions
            .iter()
            .all(|[x, _, z]| x.abs().max(z.abs()) > 4.0)
    );
    assert!(mesh.tools.contains(&0) && mesh.tools.contains(&1));
    assert!(
        mesh.normals
            .iter()
            .all(|n| (n.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 0.001)
    );
}

#[test]
fn snapmaker_logical_tools_above_four_keep_their_color_index() {
    let path = parse(b"M83\nG1 X0 Y0 Z0.2\nT17\nG1 X10 E1\nT31\nG1 Y10 E1\n").unwrap();
    assert_eq!(
        path.iter().map(|line| line.tool).collect::<Vec<_>>(),
        [17, 31]
    );
}

#[test]
fn model_uses_available_triangle_budget_to_resolve_a_sleeve() {
    let mut path = Vec::new();
    for layer in 1..=60 {
        let point = |step: usize| {
            let angle = step as f32 * std::f32::consts::TAU / 120.;
            [30. * angle.cos(), 30. * angle.sin()]
        };
        for step in 0..120 {
            path.push(Line {
                a: point(step),
                b: point(step + 1),
                z: layer as f32 * 0.2,
                width: 0.46,
                height: 0.2,
                tool: 0,
            });
        }
    }
    let mesh = surface::build(&path).unwrap();
    assert!(
        (48_000..=75_000).contains(&mesh.triangles.len()),
        "sleeve triangles: {}",
        mesh.triangles.len()
    );
    assert!(mesh.positions.iter().all(|[x, _, z]| x.hypot(*z) > 28.));
}
