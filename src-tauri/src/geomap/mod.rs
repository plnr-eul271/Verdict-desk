use std::collections::HashMap;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rusqlite::Connection;

use crate::error::AppError;
use crate::models::{
    GeoBounds, GeoCluster, GeoJsonFeature, GeoJsonFeatureCollection, GeoJsonFeatureProperties,
    GeoJsonGeometry, GeoMapPayload, GeoMapQuery, GeoMarker, GeoMarkerKind,
};
use crate::parser::exif_geo::{haversine_distance_meters, GEO_LINK_RADIUS_METERS};

const DEFAULT_CLUSTER_RADIUS_METERS: f64 = 250.0;
const METERS_PER_DEGREE_LAT: f64 = 111_320.0;

struct EntityRow {
    id: String,
    name: String,
    inn: Option<String>,
    cadastral_number: Option<String>,
    address: Option<String>,
    object_type: String,
    lat: Option<f64>,
    lon: Option<f64>,
    total_fines_rub: f64,
}

struct PhotoRow {
    id: String,
    case_id: String,
    file_name: String,
    file_path: String,
    lat: f64,
    lon: f64,
    taken_at: Option<String>,
    camera: Option<String>,
    case_title: String,
    thumb_path: Option<String>,
}

struct CaseRow {
    id: String,
    title: String,
    entity_id: Option<String>,
    status: String,
}

fn validate_coordinates(lat: f64, lon: f64) -> Result<(), AppError> {
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(AppError::Settings(format!(
            "invalid latitude '{lat}', expected -90..90"
        )));
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(AppError::Settings(format!(
            "invalid longitude '{lon}', expected -180..180"
        )));
    }
    Ok(())
}

fn load_thumbnail_data_url(path: Option<&str>) -> Option<String> {
    let path = path?.trim();
    if path.is_empty() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}

fn load_entities(connection: &Connection) -> Result<Vec<EntityRow>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, name, inn, cadastral_number, address, object_type, lat, lon, total_fines_rub FROM entities ORDER BY created_at ASC, id ASC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(EntityRow {
            id: row.get(0)?,
            name: row.get(1)?,
            inn: row.get(2)?,
            cadastral_number: row.get(3)?,
            address: row.get(4)?,
            object_type: row.get(5)?,
            lat: row.get(6)?,
            lon: row.get(7)?,
            total_fines_rub: row.get(8)?,
        })
    })?;
    let mut entities = Vec::new();
    for row in rows {
        entities.push(row?);
    }
    Ok(entities)
}

fn load_cases(connection: &Connection) -> Result<Vec<CaseRow>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, title, entity_id, status FROM cases ORDER BY created_at DESC, id ASC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(CaseRow {
            id: row.get(0)?,
            title: row.get(1)?,
            entity_id: row.get(2)?,
            status: row.get(3)?,
        })
    })?;
    let mut cases = Vec::new();
    for row in rows {
        cases.push(row?);
    }
    Ok(cases)
}

fn load_photo_rows(connection: &Connection, case_filter: Option<&str>) -> Result<Vec<PhotoRow>, AppError> {
    let base_sql = "SELECT a.id, a.case_id, a.file_name, a.file_path, a.exif_lat, a.exif_lon, a.exif_taken_at, a.exif_camera, c.title, t.thumb_path FROM case_attachments a JOIN cases c ON c.id = a.case_id LEFT JOIN photo_thumbnails t ON t.attachment_id = a.id WHERE a.file_type = 'photo' AND a.exif_lat IS NOT NULL AND a.exif_lon IS NOT NULL";
    let mut rows_out = Vec::new();
    if let Some(case_id) = case_filter {
        let sql = format!("{base_sql} AND a.case_id = ?1 ORDER BY a.rowid ASC");
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map([case_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<f64>>(4)?,
                row.get::<_, Option<f64>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, Option<String>>(9)?,
            ))
        })?;
        for row in rows {
            let (
                id,
                case_id,
                file_name,
                file_path,
                lat,
                lon,
                taken_at,
                camera,
                case_title,
                thumb_path,
            ) = row?;
            if let (Some(lat), Some(lon)) = (lat, lon) {
                rows_out.push(PhotoRow {
                    id,
                    case_id,
                    file_name,
                    file_path,
                    lat,
                    lon,
                    taken_at,
                    camera,
                    case_title,
                    thumb_path,
                });
            }
        }
    } else {
        let sql = format!("{base_sql} ORDER BY a.rowid ASC");
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<f64>>(4)?,
                row.get::<_, Option<f64>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, Option<String>>(9)?,
            ))
        })?;
        for row in rows {
            let (
                id,
                case_id,
                file_name,
                file_path,
                lat,
                lon,
                taken_at,
                camera,
                case_title,
                thumb_path,
            ) = row?;
            if let (Some(lat), Some(lon)) = (lat, lon) {
                rows_out.push(PhotoRow {
                    id,
                    case_id,
                    file_name,
                    file_path,
                    lat,
                    lon,
                    taken_at,
                    camera,
                    case_title,
                    thumb_path,
                });
            }
        }
    }
    Ok(rows_out)
}

fn load_photo_links(connection: &Connection) -> Result<HashMap<String, Vec<(String, String, String)>>, AppError> {
    let mut statement = connection.prepare(
        "SELECT l.attachment_id, l.entity_id, e.name, e.object_type FROM photo_geo_links l JOIN entities e ON e.id = l.entity_id ORDER BY l.attachment_id ASC, l.distance_m ASC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut links: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
    for row in rows {
        let (attachment_id, entity_id, entity_name, object_type) = row?;
        links
            .entry(attachment_id)
            .or_default()
            .push((entity_id, entity_name, object_type));
    }
    Ok(links)
}

fn load_case_photo_centers(connection: &Connection) -> Result<HashMap<String, (f64, f64, i64)>, AppError> {
    let mut statement = connection.prepare(
        "SELECT case_id, AVG(exif_lat), AVG(exif_lon), COUNT(*) FROM case_attachments WHERE file_type = 'photo' AND exif_lat IS NOT NULL AND exif_lon IS NOT NULL GROUP BY case_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<f64>>(1)?,
            row.get::<_, Option<f64>>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })?;
    let mut centers = HashMap::new();
    for row in rows {
        let (case_id, lat, lon, count) = row?;
        if let (Some(lat), Some(lon)) = (lat, lon) {
            centers.insert(case_id, (lat, lon, count));
        }
    }
    Ok(centers)
}

fn compute_bounds(markers: &[GeoMarker]) -> Option<GeoBounds> {
    let mut iter = markers.iter();
    let first = iter.next()?;
    let mut south = first.lat;
    let mut north = first.lat;
    let mut west = first.lon;
    let mut east = first.lon;
    for marker in iter {
        south = south.min(marker.lat);
        north = north.max(marker.lat);
        west = west.min(marker.lon);
        east = east.max(marker.lon);
    }
    Some(GeoBounds {
        south,
        west,
        north,
        east,
    })
}

fn build_geojson(markers: &[GeoMarker]) -> GeoJsonFeatureCollection {
    let features = markers
        .iter()
        .map(|marker| GeoJsonFeature {
            feature_type: "Feature".to_string(),
            id: marker.id.clone(),
            geometry: GeoJsonGeometry {
                geometry_type: "Point".to_string(),
                coordinates: [marker.lon, marker.lat],
            },
            properties: GeoJsonFeatureProperties {
                marker_id: marker.id.clone(),
                kind: marker.kind.clone(),
                title: marker.title.clone(),
                case_id: marker.case_id.clone(),
                entity_id: marker.entity_id.clone(),
                deep_link: marker.deep_link.clone(),
            },
        })
        .collect();
    GeoJsonFeatureCollection {
        feature_type: "FeatureCollection".to_string(),
        features,
    }
}

fn cluster_markers(markers: &[GeoMarker], radius_meters: f64) -> Vec<GeoCluster> {
    if markers.is_empty() {
        return Vec::new();
    }
    let reference_lat = markers.iter().map(|marker| marker.lat).sum::<f64>() / markers.len() as f64;
    let d_lat = (radius_meters / METERS_PER_DEGREE_LAT).max(1e-9);
    let lon_scale = reference_lat.to_radians().cos().abs().max(0.01);
    let d_lon = (d_lat / lon_scale).max(1e-9);
    let mut buckets: HashMap<(i64, i64), Vec<&GeoMarker>> = HashMap::new();
    for marker in markers {
        let cell_lat = (marker.lat / d_lat).floor() as i64;
        let cell_lon = (marker.lon / d_lon).floor() as i64;
        buckets.entry((cell_lat, cell_lon)).or_default().push(marker);
    }
    let mut clusters = Vec::new();
    for ((cell_lat, cell_lon), group) in buckets {
        let count = group.len();
        let lat = group.iter().map(|marker| marker.lat).sum::<f64>() / count as f64;
        let lon = group.iter().map(|marker| marker.lon).sum::<f64>() / count as f64;
        let mut kinds: Vec<GeoMarkerKind> = Vec::new();
        for marker in &group {
            if !kinds.contains(&marker.kind) {
                kinds.push(marker.kind.clone());
            }
        }
        let bounds = compute_bounds(
            &group
                .iter()
                .map(|marker| (*marker).clone())
                .collect::<Vec<_>>(),
        )
        .unwrap_or(GeoBounds {
            south: lat,
            west: lon,
            north: lat,
            east: lon,
        });
        clusters.push(GeoCluster {
            id: format!("cluster:{cell_lat}:{cell_lon}"),
            lat,
            lon,
            count,
            kinds,
            marker_ids: group.iter().map(|marker| marker.id.clone()).collect(),
            radius_meters,
            bounds,
        });
    }
    clusters.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.id.cmp(&right.id))
    });
    clusters
}

pub fn query_geo_map(
    connection: &Connection,
    request: &GeoMapQuery,
) -> Result<GeoMapPayload, AppError> {
    let center = match (request.center_lat, request.center_lon) {
        (Some(lat), Some(lon)) => {
            validate_coordinates(lat, lon)?;
            Some((lat, lon))
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(AppError::Settings(
                "center_lat and center_lon must both be provided".to_string(),
            ));
        }
        (None, None) => None,
    };
    if let Some(radius) = request.radius_meters {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(AppError::Settings(
                "radius_meters must be a positive finite number".to_string(),
            ));
        }
        if center.is_none() {
            return Err(AppError::Settings(
                "radius_meters requires center_lat and center_lon".to_string(),
            ));
        }
    }
    let cluster_radius = request
        .cluster_radius_meters
        .unwrap_or(DEFAULT_CLUSTER_RADIUS_METERS);
    if !cluster_radius.is_finite() || cluster_radius <= 0.0 {
        return Err(AppError::Settings(
            "cluster_radius_meters must be a positive finite number".to_string(),
        ));
    }
    let include_photos = request.include_photos.unwrap_or(true);
    let include_entities = request.include_entities.unwrap_or(true);
    let include_cases = request.include_cases.unwrap_or(true);
    let case_filter = request
        .case_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let object_type_filter = request
        .object_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let entities = load_entities(connection)?;
    let entity_map: HashMap<String, &EntityRow> = entities.iter().map(|entity| (entity.id.clone(), entity)).collect();
    let entities_with_coords: Vec<&EntityRow> = entities
        .iter()
        .filter(|entity| entity.lat.is_some() && entity.lon.is_some())
        .collect();
    let cases = load_cases(connection)?;
    let mut cases_by_entity: HashMap<String, Vec<&CaseRow>> = HashMap::new();
    for case in &cases {
        if let Some(entity_id) = case.entity_id.as_deref() {
            cases_by_entity.entry(entity_id.to_string()).or_default().push(case);
        }
    }
    let photo_links = load_photo_links(connection)?;
    let case_photo_centers = load_case_photo_centers(connection)?;
    let photo_rows = if include_photos {
        load_photo_rows(connection, case_filter)?
    } else {
        Vec::new()
    };

    let mut markers: Vec<GeoMarker> = Vec::new();

    if include_entities {
        for entity in &entities {
            let (Some(lat), Some(lon)) = (entity.lat, entity.lon) else {
                continue;
            };
            let linked_cases = cases_by_entity
                .get(&entity.id)
                .map(|list| list.as_slice())
                .unwrap_or(&[]);
            let linked_case_ids: Vec<String> = linked_cases.iter().map(|case| case.id.clone()).collect();
            let primary_case = linked_cases.first();
            let deep_link = match primary_case {
                Some(case) => format!("case://{}", case.id),
                None => format!("entity://{}", entity.id),
            };
            let subtitle = entity
                .inn
                .as_deref()
                .map(|inn| format!("ИНН {inn}"))
                .or_else(|| entity.cadastral_number.clone())
                .or_else(|| entity.address.clone());
            markers.push(GeoMarker {
                id: format!("entity:{}", entity.id),
                kind: GeoMarkerKind::Entity,
                lat,
                lon,
                title: entity.name.clone(),
                subtitle,
                case_id: primary_case.map(|case| case.id.clone()),
                case_title: primary_case.map(|case| case.title.clone()),
                linked_case_ids,
                entity_id: Some(entity.id.clone()),
                entity_name: Some(entity.name.clone()),
                attachment_id: None,
                thumbnail_data_url: None,
                taken_at: None,
                camera: None,
                file_name: None,
                file_path: None,
                object_type: Some(entity.object_type.clone()),
                total_fines_rub: Some(entity.total_fines_rub),
                linked_entity_ids: Vec::new(),
                linked_entity_names: Vec::new(),
                deep_link: Some(deep_link),
                distance_meters: None,
            });
        }
    }

    if include_photos {
        for photo in &photo_rows {
            let mut links = photo_links.get(&photo.id).cloned().unwrap_or_default();
            if links.is_empty() {
                let mut fallback: Vec<(String, String, String, f64)> = Vec::new();
                for entity in &entities_with_coords {
                    if let (Some(entity_lat), Some(entity_lon)) = (entity.lat, entity.lon) {
                        let distance = haversine_distance_meters(photo.lat, photo.lon, entity_lat, entity_lon);
                        if distance <= GEO_LINK_RADIUS_METERS {
                            fallback.push((
                                entity.id.clone(),
                                entity.name.clone(),
                                entity.object_type.clone(),
                                distance,
                            ));
                        }
                    }
                }
                fallback.sort_by(|left, right| {
                    left.3
                        .partial_cmp(&right.3)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                links = fallback
                    .into_iter()
                    .map(|(entity_id, entity_name, object_type, _)| (entity_id, entity_name, object_type))
                    .collect();
            }
            let linked_entity_ids: Vec<String> = links.iter().map(|(entity_id, _, _)| entity_id.clone()).collect();
            let linked_entity_names: Vec<String> = links.iter().map(|(_, entity_name, _)| entity_name.clone()).collect();
            let first_link = links.first();
            markers.push(GeoMarker {
                id: format!("photo:{}", photo.id),
                kind: GeoMarkerKind::Photo,
                lat: photo.lat,
                lon: photo.lon,
                title: photo.file_name.clone(),
                subtitle: photo
                    .taken_at
                    .clone()
                    .or_else(|| Some(photo.case_title.clone())),
                case_id: Some(photo.case_id.clone()),
                case_title: Some(photo.case_title.clone()),
                linked_case_ids: vec![photo.case_id.clone()],
                entity_id: first_link.map(|(entity_id, _, _)| entity_id.clone()),
                entity_name: first_link.map(|(_, entity_name, _)| entity_name.clone()),
                attachment_id: Some(photo.id.clone()),
                thumbnail_data_url: load_thumbnail_data_url(photo.thumb_path.as_deref()),
                taken_at: photo.taken_at.clone(),
                camera: photo.camera.clone(),
                file_name: Some(photo.file_name.clone()),
                file_path: Some(photo.file_path.clone()),
                object_type: first_link.map(|(_, _, object_type)| object_type.clone()),
                total_fines_rub: None,
                linked_entity_ids,
                linked_entity_names,
                deep_link: Some(format!("case://{}", photo.case_id)),
                distance_meters: None,
            });
        }
    }

    if include_cases {
        for case in &cases {
            if let Some(filter_case_id) = case_filter {
                if case.id != filter_case_id {
                    continue;
                }
            }
            let entity = case
                .entity_id
                .as_deref()
                .and_then(|entity_id| entity_map.get(entity_id).copied());
            let entity_coords = entity.and_then(|entity| match (entity.lat, entity.lon) {
                (Some(lat), Some(lon)) => Some((lat, lon)),
                _ => None,
            });
            let (lat, lon, object_type) = match entity_coords {
                Some((lat, lon)) => (lat, lon, entity.map(|entity| entity.object_type.clone())),
                None => match case_photo_centers.get(&case.id) {
                    Some((lat, lon, _)) => (*lat, *lon, None),
                    None => continue,
                },
            };
            let entity_linked_cases = case
                .entity_id
                .as_deref()
                .and_then(|entity_id| cases_by_entity.get(entity_id))
                .map(|list| list.iter().map(|item| item.id.clone()).collect::<Vec<_>>())
                .unwrap_or_default();
            let mut linked_case_ids = entity_linked_cases;
            if !linked_case_ids.contains(&case.id) {
                linked_case_ids.insert(0, case.id.clone());
            }
            markers.push(GeoMarker {
                id: format!("case:{}", case.id),
                kind: GeoMarkerKind::Case,
                lat,
                lon,
                title: case.title.clone(),
                subtitle: Some(case.status.clone()),
                case_id: Some(case.id.clone()),
                case_title: Some(case.title.clone()),
                linked_case_ids,
                entity_id: case.entity_id.clone(),
                entity_name: entity.map(|entity| entity.name.clone()),
                attachment_id: None,
                thumbnail_data_url: None,
                taken_at: None,
                camera: None,
                file_name: None,
                file_path: None,
                object_type,
                total_fines_rub: entity.map(|entity| entity.total_fines_rub),
                linked_entity_ids: case
                    .entity_id
                    .as_ref()
                    .map(|entity_id| vec![entity_id.clone()])
                    .unwrap_or_default(),
                linked_entity_names: entity
                    .map(|entity| vec![entity.name.clone()])
                    .unwrap_or_default(),
                deep_link: Some(format!("case://{}", case.id)),
                distance_meters: None,
            });
        }
    }

    if let Some(filter_case_id) = case_filter {
        markers.retain(|marker| {
            marker.case_id.as_deref() == Some(filter_case_id)
                || marker.linked_case_ids.iter().any(|case_id| case_id == filter_case_id)
        });
    }
    if let Some(object_type) = object_type_filter {
        markers.retain(|marker| {
            marker
                .object_type
                .as_deref()
                .map(|value| value.eq_ignore_ascii_case(object_type))
                .unwrap_or(false)
        });
    }
    if let Some((center_lat, center_lon)) = center {
        let mut filtered = Vec::new();
        for mut marker in markers {
            let distance = haversine_distance_meters(center_lat, center_lon, marker.lat, marker.lon);
            if let Some(radius) = request.radius_meters {
                if distance > radius {
                    continue;
                }
            }
            marker.distance_meters = Some(distance);
            filtered.push(marker);
        }
        markers = filtered;
    }

    markers.sort_by(|left, right| {
        left.kind
            .as_str()
            .cmp(right.kind.as_str())
            .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
            .then_with(|| left.id.cmp(&right.id))
    });

    let total_photos = markers.iter().filter(|marker| marker.kind == GeoMarkerKind::Photo).count();
    let total_entities = markers.iter().filter(|marker| marker.kind == GeoMarkerKind::Entity).count();
    let total_cases = markers.iter().filter(|marker| marker.kind == GeoMarkerKind::Case).count();
    let bounds = compute_bounds(&markers);
    let geojson = build_geojson(&markers);
    let clusters = if request.cluster.unwrap_or(true) {
        cluster_markers(&markers, cluster_radius)
    } else {
        Vec::new()
    };

    Ok(GeoMapPayload {
        markers,
        clusters,
        geojson,
        bounds,
        total_photos,
        total_entities,
        total_cases,
        radius_meters: request.radius_meters,
        cluster_radius_meters: cluster_radius,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::models::{GeoMapQuery, GeoMarkerKind};
    use rusqlite::params;
    use std::path::PathBuf;

    fn temp_db() -> Result<(db::DbState, PathBuf), AppError> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "verdict-desk-geomap-{}-{nonce}",
            std::process::id()
        ));
        let state = db::initialize(&dir)?;
        Ok((state, dir))
    }

    fn cleanup(state: db::DbState, dir: PathBuf) {
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn geo_marker_aggregation_radius_cluster_and_links() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let now = "2025-05-01T10:00:00Z";
        let thumb_path = dir.join("thumb.jpg");
        std::fs::write(&thumb_path, b"thumb-bytes")?;
        let thumb_path_string = thumb_path.to_string_lossy().into_owned();

        connection.execute(
            "INSERT INTO entities (id, name, inn, cadastral_number, address, object_type, lat, lon, total_fines_rub, created_at) VALUES ('entity-1', 'ООО Ромашка', '7701234567', '77:01:0001001:123', 'г. Москва, ул. Ленина, д. 1', 'factory', 55.7500, 37.6200, 250000, ?1)",
            [now],
        )?;
        connection.execute(
            "INSERT INTO cases (id, entity_id, title, category, status, created_at, updated_at) VALUES ('case-1', 'entity-1', 'Полигон Ромашка', 'complaints', 'in_progress', ?1, ?1)",
            [now],
        )?;
        connection.execute(
            "INSERT INTO cases (id, title, category, status, created_at, updated_at) VALUES ('case-2', 'Дальний полигон', 'complaints', 'review', ?1, ?1)",
            [now],
        )?;
        connection.execute(
            "INSERT INTO case_attachments (id, case_id, file_name, file_path, file_type, page_count, extracted_md, exif_lat, exif_lon, exif_taken_at, exif_camera) VALUES ('photo-1', 'case-1', 'near.jpg', '/tmp/near.jpg', 'photo', 1, NULL, 55.7508, 37.6200, '2025-05-01T09:00:00Z', 'TestCam')",
            [],
        )?;
        connection.execute(
            "INSERT INTO photo_thumbnails (attachment_id, thumb_path, width, height, created_at) VALUES ('photo-1', ?1, 320, 200, ?2)",
            params![thumb_path_string, now],
        )?;
        connection.execute(
            "INSERT INTO case_attachments (id, case_id, file_name, file_path, file_type, page_count, extracted_md, exif_lat, exif_lon, exif_taken_at, exif_camera) VALUES ('photo-2', 'case-2', 'far.jpg', '/tmp/far.jpg', 'photo', 1, NULL, 59.9343, 30.3351, '2025-05-02T09:00:00Z', 'TestCam')",
            [],
        )?;
        connection.execute(
            "INSERT INTO photo_geo_links (attachment_id, entity_id, distance_m, linked_at) VALUES ('photo-1', 'entity-1', 88.0, ?1)",
            [now],
        )?;

        let payload = query_geo_map(&connection, &GeoMapQuery::default())?;
        assert_eq!(payload.total_photos, 2);
        assert_eq!(payload.total_entities, 1);
        assert_eq!(payload.total_cases, 2);
        assert_eq!(payload.markers.len(), 5);
        assert_eq!(payload.geojson.features.len(), 5);
        let near_photo = payload
            .markers
            .iter()
            .find(|marker| marker.kind == GeoMarkerKind::Photo && marker.id == "photo:photo-1")
            .ok_or_else(|| AppError::Settings("near photo marker missing".to_string()))?;
        assert_eq!(near_photo.linked_entity_ids, vec!["entity-1".to_string()]);
        assert!(near_photo
            .thumbnail_data_url
            .as_deref()
            .unwrap_or("")
            .starts_with("data:image/jpeg;base64,"));
        assert_eq!(near_photo.case_id.as_deref(), Some("case-1"));
        assert_eq!(near_photo.deep_link.as_deref(), Some("case://case-1"));
        let feature = payload
            .geojson
            .features
            .iter()
            .find(|feature| feature.id == "photo:photo-1")
            .ok_or_else(|| AppError::Settings("geo feature missing".to_string()))?;
        assert_eq!(feature.geometry.coordinates, [37.6200, 55.7508]);

        let radius_payload = query_geo_map(
            &connection,
            &GeoMapQuery {
                center_lat: Some(55.75),
                center_lon: Some(37.62),
                radius_meters: Some(5000.0),
                ..GeoMapQuery::default()
            },
        )?;
        assert!(radius_payload.markers.iter().all(|marker| {
            marker
                .distance_meters
                .map(|distance| distance <= 5000.0)
                .unwrap_or(false)
        }));
        assert!(radius_payload.total_photos == 1);
        assert!(radius_payload.total_cases == 1);
        assert!(radius_payload
            .markers
            .iter()
            .all(|marker| marker.id != "photo:photo-2"));

        let cluster_payload = query_geo_map(
            &connection,
            &GeoMapQuery {
                cluster: Some(true),
                cluster_radius_meters: Some(500.0),
                ..GeoMapQuery::default()
            },
        )?;
        assert!(cluster_payload
            .clusters
            .iter()
            .any(|cluster| cluster.count >= 3
                && cluster.kinds.contains(&GeoMarkerKind::Photo)
                && cluster.kinds.contains(&GeoMarkerKind::Entity)
                && cluster.kinds.contains(&GeoMarkerKind::Case)));

        let typed_payload = query_geo_map(
            &connection,
            &GeoMapQuery {
                object_type: Some("factory".to_string()),
                ..GeoMapQuery::default()
            },
        )?;
        assert!(typed_payload.markers.iter().all(|marker| {
            marker
                .object_type
                .as_deref()
                .map(|value| value == "factory")
                .unwrap_or(false)
        }));
        assert!(typed_payload.markers.iter().any(|marker| marker.id == "entity:entity-1"));
        assert!(typed_payload.markers.iter().all(|marker| marker.case_id.as_deref() != Some("case-2")));

        let case_payload = query_geo_map(
            &connection,
            &GeoMapQuery {
                case_id: Some("case-2".to_string()),
                ..GeoMapQuery::default()
            },
        )?;
        assert_eq!(case_payload.total_photos, 1);
        assert_eq!(case_payload.total_cases, 1);
        assert_eq!(case_payload.total_entities, 0);
        assert!(case_payload.markers.iter().all(|marker| {
            marker.case_id.as_deref() == Some("case-2")
                || marker.linked_case_ids.iter().any(|case_id| case_id == "case-2")
        }));

        assert!(query_geo_map(
            &connection,
            &GeoMapQuery {
                center_lat: Some(55.75),
                center_lon: None,
                ..GeoMapQuery::default()
            },
        )
        .is_err());
        assert!(query_geo_map(
            &connection,
            &GeoMapQuery {
                radius_meters: Some(1000.0),
                ..GeoMapQuery::default()
            },
        )
        .is_err());

        drop(connection);
        cleanup(state, dir);
        Ok(())
    }

    #[test]
    fn photo_fallback_haversine_link_finds_nearby_entity() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let now = "2025-05-01T10:00:00Z";
        connection.execute(
            "INSERT INTO entities (id, name, object_type, lat, lon, total_fines_rub, created_at) VALUES ('entity-near', 'Лесной участок', 'forest', 55.7500, 37.6200, 0, ?1)",
            [now],
        )?;
        connection.execute(
            "INSERT INTO cases (id, entity_id, title, category, status, created_at, updated_at) VALUES ('case-near', 'entity-near', 'Осмотр леса', 'inspections', 'done', ?1, ?1)",
            [now],
        )?;
        connection.execute(
            "INSERT INTO case_attachments (id, case_id, file_name, file_path, file_type, page_count, extracted_md, exif_lat, exif_lon, exif_taken_at, exif_camera) VALUES ('photo-fallback', 'case-near', 'forest.jpg', '/tmp/forest.jpg', 'photo', 1, NULL, 55.7510, 37.6200, '2025-05-01T09:00:00Z', NULL)",
            [],
        )?;
        let payload = query_geo_map(
            &connection,
            &GeoMapQuery {
                include_entities: Some(false),
                include_cases: Some(false),
                cluster: Some(false),
                ..GeoMapQuery::default()
            },
        )?;
        assert_eq!(payload.markers.len(), 1);
        let marker = &payload.markers[0];
        assert_eq!(marker.kind, GeoMarkerKind::Photo);
        assert!(marker.linked_entity_ids.iter().any(|id| id == "entity-near"));
        assert!(payload.clusters.is_empty());
        drop(connection);
        cleanup(state, dir);
        Ok(())
    }
}
