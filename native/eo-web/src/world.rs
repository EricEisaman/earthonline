//! World loading. Model only, no window, no GPU.
//! City + Elevation + LandCover + CaStandards -> build_scene_with_cuts.
//! Web slice 1 uses ground scale 1.0, the native `--ground-scale 1.0` A/B,
//! so no hand-built records are needed.

use std::collections::HashMap;

use eo_data::{CaStandards, City, ElevationGrid, Frame, LandCover};
use eo_render::scene::{Scene, SceneInputs, build_scene_with_cuts};

use crate::fetch::{fetch_bytes, gunzip};
use crate::log;

pub(crate) struct SceneData {
    pub(crate) scene: Scene,
    pub(crate) spawn: [f32; 2],
    pub(crate) ground: f32,
}

pub(crate) async fn load_scene() -> Result<SceneData, String> {
    let city_raw = fetch_bytes("data/sf/sf-city.json.gz").await?;
    let pack_raw = fetch_bytes("data/sf/sf-footprints.json.gz").await?;
    let supp_raw = fetch_bytes("data/sf/sf-footprint-supplement.json").await?;
    let elev_raw = fetch_bytes("data/sf/sf-elevation.bin.gz").await?;
    let land_raw = fetch_bytes("data/sf/sf-land-cover.bin.gz").await?;

    let city = City::load_from_bytes(&city_raw, &pack_raw, &supp_raw, 1.0, None)
        .map_err(|e| format!("city: {e:#}"))?;
    log(&format!(
        "city: {} buildings, {} roads, merge dropped {}",
        city.buildings.len(),
        city.roads.len(),
        city.merge.dropped_degenerate
    ));

    let elev_bytes = gunzip(&elev_raw)?;
    let elevation = ElevationGrid::decode(&elev_bytes).map_err(|e| format!("elevation: {e:#}"))?;
    log(&format!(
        "elevation: {} x {}, cell {}",
        elevation.meta.width, elevation.meta.height, elevation.meta.cell_size
    ));

    let land_bytes = gunzip(&land_raw)?;
    let frame = Frame::sf();
    let land = LandCover::decode(&land_bytes, frame).map_err(|e| format!("land cover: {e:#}"))?;

    let standards = CaStandards::bundled().map_err(|e| format!("standards: {e:#}"))?;

    let scene = build_scene_with_cuts(
        &SceneInputs {
            city: &city,
            elevation: &elevation,
            land: Some(&land),
            standards: &standards,
            authored: &HashMap::new(),
            terrain_lod: true,
            kit_groups: &[],
            carpet: None,
            street: None,
            skirts: &[],
            box_floor: None,
            skip_building: None,
            ground_tone: None,
            smooth_terrain: false,
        },
        None,
    )
    .map_err(|e| format!("scene: {e:#}"))?;
    log(&format!(
        "scene: {} objects, {} triangles",
        scene.stats.objects, scene.stats.triangles
    ));

    let cx = elevation.meta.origin_x + (elevation.meta.width as f64 * elevation.meta.cell_size) / 2.0;
    let cz = elevation.meta.origin_z + (elevation.meta.height as f64 * elevation.meta.cell_size) / 2.0;
    let ground = elevation.ground(cx, cz) as f32;
    Ok(SceneData {
        scene,
        spawn: [cx as f32, cz as f32],
        ground,
    })
}