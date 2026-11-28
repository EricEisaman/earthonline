//! City loading from bytes, for web.
//!
//! Same merge as `City::load_at`, from already fetched bytes.
//! Native reads the three files then calls this.
//! Web fetches the same three files and calls this.
//! No fallback, no fake. `repo_root` is only needed when `s != 1.0`.

use super::{
    Building, BuildingSource, BuildingTags, City, MergeReport, RawBuilding, RawCity, RawPack,
    RawSupplement, Road, flat_to_ring, layer_of, plan_report, resolve_height, ring_area,
    LANDMARK_EXCLUDED_RECORDS, SUPERSEDED_FOOTPRINTS, SUPPLEMENT_PACK_MATCH_M,
};
use anyhow::{Context, Result, anyhow, bail};
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

fn decompress_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut out = Vec::with_capacity(bytes.len() * 6);
        GzDecoder::new(&bytes[..]).read_to_end(&mut out)?;
        Ok(out)
    } else {
        Ok(bytes.to_vec())
    }
}

fn parse_json_bytes<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T> {
    let decompressed = decompress_bytes(bytes)?;
    serde_json::from_slice(&decompressed).context("parsing bytes")
}

impl City {
    pub fn load_from_bytes(
        city_bytes: &[u8],
        pack_bytes: &[u8],
        supplement_bytes: &[u8],
        s: f64,
        repo_root: Option<&Path>,
    ) -> Result<City> {
        let mut raw: RawCity = parse_json_bytes(city_bytes)?;
        if raw.meta.projection.axes != "x east, z south, metres" {
            bail!("sf-city.json: unexpected frame '{}'", raw.meta.projection.axes);
        }
        let pack: RawPack = parse_json_bytes(pack_bytes)?;
        let supplement: Vec<RawBuilding> = match parse_json_bytes::<RawSupplement>(supplement_bytes) {
            Ok(s) => s.buildings,
            Err(_) => vec![],
        };
        let mut merge = MergeReport {
            extract_records: raw.detail_buildings.len(),
            pack_records: pack.detail_buildings.len(),
            supplement_records: supplement.len(),
            ..Default::default()
        };

        let mut grid: HashMap<(i64, i64), Vec<[f64; 2]>> = HashMap::new();
        for s in &supplement {
            if let Some(c) = s.centroid {
                grid.entry(((c[0] / 4.0).floor() as i64, (c[1] / 4.0).floor() as i64))
                    .or_default()
                    .push(c);
            }
        }
        let near_supplement = |c: [f64; 2]| -> bool {
            let (gx, gz) = ((c[0] / 4.0).floor() as i64, (c[1] / 4.0).floor() as i64);
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if let Some(v) = grid.get(&(gx + dx, gz + dz)) {
                        if v.iter().any(|s| (s[0] - c[0]).hypot(s[1] - c[1]) <= SUPPLEMENT_PACK_MATCH_M) {
                            return true;
                        }
                    }
                }
            }
            false
        };
        let pack_kept: Vec<RawBuilding> = pack
            .detail_buildings
            .into_iter()
            .filter(|b| !b.centroid.map(near_supplement).unwrap_or(false))
            .collect();
        merge.pack_dropped_for_supplement = merge.pack_records - pack_kept.len();

        let superseded: HashSet<String> = pack_kept
            .iter()
            .flat_map(|b| b.supersedes.iter().map(|i| i.key()))
            .collect();
        merge.superseded_ids = superseded.len();
        let extract_kept: Vec<RawBuilding> = raw
            .detail_buildings
            .into_iter()
            .filter(|b| !superseded.contains(&b.id.key()))
            .collect();
        merge.extract_dropped_superseded = merge.extract_records - extract_kept.len();

        let mut buildings = Vec::with_capacity(extract_kept.len() + supplement.len() + pack_kept.len());
        let tagged = extract_kept
            .into_iter()
            .map(|b| (b, BuildingSource::Extract))
            .chain(supplement.into_iter().map(|b| (b, BuildingSource::Supplement)))
            .chain(pack_kept.into_iter().map(|b| (b, BuildingSource::Pack)));
        for (b, source) in tagged {
            let key = b.id.key();
            if b.location.as_deref() == Some("underground") || SUPERSEDED_FOOTPRINTS.contains(&key.as_str()) {
                merge.dropped_not_at_grade += 1;
                continue;
            }
            if LANDMARK_EXCLUDED_RECORDS.contains(&key.as_str()) {
                merge.dropped_landmark_excluded += 1;
                continue;
            }
            let (ring, closed) = flat_to_ring(&b.points);
            let area = ring_area(&ring);
            if ring.len() < 3 || area <= 0.0 {
                merge.dropped_degenerate += 1;
                continue;
            }
            let height = resolve_height(&b, area) as f32;
            let tags = BuildingTags {
                building: b.building.clone().unwrap_or_default(),
                amenity: b.amenity.clone().unwrap_or_default(),
                name: b.name.clone().unwrap_or_default(),
                levels: b.levels,
                height: b.height,
                area: b.area,
                trade_source: b.trade_source.clone(),
            };
            buildings.push(Building {
                id: key,
                source,
                height,
                ring,
                closed,
                points: b.points,
                tags,
            });
        }

        let plan_report_of = if s != 1.0 {
            let root = repo_root.ok_or_else(|| {
                anyhow!("City::load_from_bytes with scale != 1.0 needs repo_root for hand-built records")
            })?;
            let moved = crate::groundscale::hand_built_records(root)?;
            let ways: Vec<Vec<[f64; 2]>> = raw
                .roads
                .iter()
                .filter(|r| crate::standards::is_vehicle_way(&r.highway))
                .map(|r| r.points.chunks_exact(2).map(|c| [c[0], c[1]]).collect())
                .collect();
            let records: Vec<(&str, &[f64])> =
                buildings.iter().map(|b| (b.id.as_str(), b.points.as_slice())).collect();
            let mut plan = crate::groundscale::GroundPlan::build(s, &moved, &records, &ways);
            for b in buildings.iter_mut() {
                plan.place(&b.id, &mut b.points);
                b.ring = flat_to_ring(&b.points).0;
            }
            for (a, b, ring) in &plan.seams {
                let h = |k: &str| buildings.iter().find(|r| r.id == k).map(|r| r.height).unwrap_or(0.0);
                let height = h(a).min(h(b));
                if height <= 0.0 {
                    continue;
                }
                let mut points: Vec<f64> = ring.iter().flat_map(|p| [p[0], p[1]]).collect();
                points.extend_from_slice(&[ring[0][0], ring[0][1]]);
                let tags = BuildingTags {
                    building: "yes".into(),
                    height: Some(height as f64),
                    ..Default::default()
                };
                buildings.push(Building {
                    id: format!("seam-{a}-{b}"),
                    source: BuildingSource::Pack,
                    height,
                    ring: flat_to_ring(&points).0,
                    closed: true,
                    points,
                    tags,
                });
            }
            if s == crate::groundscale::scale() {
                crate::groundscale::set_record_shifts(plan.shifts.clone());
                plan_report(&plan.report, s);
            }
            Some(plan.report)
        } else {
            None
        };

        let gs = s;
        crate::movable_spans::add_to(&mut raw.roads);
        let roads = raw
            .roads
            .into_iter()
            .map(|r| Road {
                id: r.id.key(),
                name: r.name,
                highway: r.highway,
                lanes: r.lanes.map(|l| l.max(1.0) as u32).unwrap_or(1),
                maxspeed: r.maxspeed,
                bridge: r.bridge,
                tunnel: r.tunnel,
                layer: layer_of(&r.layer),
                points: r
                    .points
                    .chunks_exact(2)
                    .map(|c| [(c[0] * gs) as f32, (c[1] * gs) as f32])
                    .collect(),
                points64: r.points.chunks_exact(2).map(|c| [c[0] * gs, c[1] * gs]).collect(),
            })
            .collect();

        Ok(City {
            signals: raw.signals.len(),
            meta: raw.meta,
            buildings,
            roads,
            merge,
            ground_plan: plan_report_of,
        })
    }
}