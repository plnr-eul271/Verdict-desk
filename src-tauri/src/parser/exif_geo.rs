use std::io::Cursor;

use exif::{In, Tag, Value};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::error::AppError;
use crate::models::ExifInfo;

pub const THUMBNAIL_MAX_WIDTH: u32 = 320;
pub const GEO_LINK_RADIUS_METERS: f64 = 500.0;

#[derive(Debug, Clone)]
pub struct Thumbnail {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn rational_to_f64(value: &Value) -> Option<Vec<f64>> {
    match value {
        Value::Rational(items) => Some(
            items
                .iter()
                .map(|item| {
                    if item.denom == 0 {
                        0.0
                    } else {
                        f64::from(item.num) / f64::from(item.denom)
                    }
                })
                .collect(),
        ),
        Value::SRational(items) => Some(
            items
                .iter()
                .map(|item| {
                    if item.denom == 0 {
                        0.0
                    } else {
                        f64::from(item.num) / f64::from(item.denom)
                    }
                })
                .collect(),
        ),
        Value::Double(items) => Some(items.clone()),
        Value::Float(items) => Some(items.iter().map(|item| f64::from(*item)).collect()),
        Value::Long(items) => Some(items.iter().map(|item| f64::from(*item)).collect()),
        _ => None,
    }
}

pub fn dms_to_decimal(degrees: f64, minutes: f64, seconds: f64, negative: bool) -> f64 {
    let magnitude = degrees.abs() + minutes.abs() / 60.0 + seconds.abs() / 3600.0;
    let sign = if degrees.is_sign_negative() || negative {
        -1.0
    } else {
        1.0
    };
    sign * magnitude
}

fn field_ascii(exif: &exif::Exif, tag: Tag) -> Option<String> {
    let field = exif.get_field(tag, In::PRIMARY)?;
    match &field.value {
        Value::Ascii(parts) => {
            let joined = parts
                .iter()
                .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if joined.is_empty() {
                None
            } else {
                Some(joined)
            }
        }
        _ => {
            let display = field.display_value().to_string();
            let trimmed = display.trim().trim_matches('"').to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
    }
}

fn gps_coordinate(exif: &exif::Exif, coordinate_tag: Tag, ref_tag: Tag) -> Option<f64> {
    let field = exif.get_field(coordinate_tag, In::PRIMARY)?;
    let values = rational_to_f64(&field.value)?;
    let degrees = *values.first()?;
    let minutes = values.get(1).copied().unwrap_or(0.0);
    let seconds = values.get(2).copied().unwrap_or(0.0);
    let reference = field_ascii(exif, ref_tag).unwrap_or_default().to_uppercase();
    let negative = reference.starts_with('S') || reference.starts_with('W');
    let decimal = dms_to_decimal(degrees, minutes, seconds, negative);
    if decimal.is_finite() && (-180.0..=180.0).contains(&decimal) {
        Some(decimal)
    } else {
        None
    }
}

fn normalize_datetime(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('\0');
    if trimmed.is_empty() {
        return None;
    }
    if let Some((date, time)) = trimmed.split_once(' ') {
        let date = date.trim().replace(':', "-");
        let time = time.trim();
        if date.len() == 10 {
            return Some(format!("{date}T{time}"));
        }
    }
    Some(trimmed.to_string())
}

fn exif_to_info(exif: &exif::Exif) -> ExifInfo {
    let lat = gps_coordinate(exif, Tag::GPSLatitude, Tag::GPSLatitudeRef);
    let lon = gps_coordinate(exif, Tag::GPSLongitude, Tag::GPSLongitudeRef);
    let taken_at = field_ascii(exif, Tag::DateTimeOriginal)
        .and_then(|value| normalize_datetime(&value))
        .or_else(|| {
            field_ascii(exif, Tag::DateTimeDigitized).and_then(|value| normalize_datetime(&value))
        });
    let make = field_ascii(exif, Tag::Make).map(|value| value.trim().to_string());
    let model = field_ascii(exif, Tag::Model).map(|value| value.trim().to_string());
    let camera = match (make.as_deref(), model.as_deref()) {
        (Some(make), Some(model)) if model.to_lowercase().starts_with(&make.to_lowercase()) => {
            Some(model.to_string())
        }
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (None, Some(model)) => Some(model.to_string()),
        (Some(make), None) => Some(make.to_string()),
        (None, None) => None,
    };
    ExifInfo {
        lat,
        lon,
        taken_at,
        camera,
        make,
        model,
    }
}

pub fn extract_exif(bytes: &[u8]) -> ExifInfo {
    let mut cursor = Cursor::new(bytes);
    let reader = exif::Reader::new();
    match reader.read_from_container(&mut cursor) {
        Ok(exif) => exif_to_info(&exif),
        Err(_) => ExifInfo {
            lat: None,
            lon: None,
            taken_at: None,
            camera: None,
            make: None,
            model: None,
        },
    }
}

pub fn extract_exif_from_tiff_bytes(tiff: &[u8]) -> Result<ExifInfo, AppError> {
    let reader = exif::Reader::new();
    let exif = reader
        .read_raw(tiff.to_vec())
        .map_err(|error| AppError::Exif(format!("failed to parse EXIF data: {error}")))?;
    Ok(exif_to_info(&exif))
}

pub fn generate_thumbnail(bytes: &[u8]) -> Result<Thumbnail, AppError> {
    let decoded = image::load_from_memory(bytes)
        .map_err(|error| AppError::Exif(format!("failed to decode photo image: {error}")))?;
    let resized = if decoded.width() > THUMBNAIL_MAX_WIDTH {
        let ratio = THUMBNAIL_MAX_WIDTH as f32 / decoded.width() as f32;
        let height = ((decoded.height() as f32) * ratio).round().max(1.0) as u32;
        decoded.resize_exact(THUMBNAIL_MAX_WIDTH, height, FilterType::Lanczos3)
    } else {
        decoded
    };
    let rgb = resized.to_rgb8();
    let width = rgb.width();
    let height = rgb.height();
    let mut output = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut output, 82);
    encoder
        .encode_image(&rgb)
        .map_err(|error| AppError::Exif(format!("failed to encode photo thumbnail: {error}")))?;
    Ok(Thumbnail {
        bytes: output,
        width,
        height,
    })
}

pub fn haversine_distance_meters(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let delta_phi = (lat2 - lat1).to_radians();
    let delta_lambda = (lon2 - lon1).to_radians();
    let a = (delta_phi / 2.0).sin().powi(2)
        + phi1.cos() * phi2.cos() * (delta_lambda / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().asin();
    EARTH_RADIUS_M * c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_exif_bytes() -> (Vec<u8>, Vec<u8>) {
        let make = b"TestCam\0";
        let model = b"Model X\0";
        let datetime = b"2024:05:17 12:34:56\0";

        let ifd0_offset = 8usize;
        let ifd0_entries = 4u16;
        let ifd0_size = 2 + usize::from(ifd0_entries) * 12 + 4;
        let exif_ifd_offset = ifd0_offset + ifd0_size;
        let exif_entries = 1u16;
        let exif_ifd_size = 2 + usize::from(exif_entries) * 12 + 4;
        let gps_ifd_offset = exif_ifd_offset + exif_ifd_size;
        let gps_entries = 4u16;
        let gps_ifd_size = 2 + usize::from(gps_entries) * 12 + 4;
        let values_offset = gps_ifd_offset + gps_ifd_size;

        let make_off = values_offset;
        let model_off = make_off + make.len();
        let datetime_off = model_off + model.len();
        let lat_arr_off = datetime_off + datetime.len();
        let lon_arr_off = lat_arr_off + 24;

        let mut data = Vec::new();
        data.extend_from_slice(b"II");
        data.extend_from_slice(&42u16.to_le_bytes());
        data.extend_from_slice(&(ifd0_offset as u32).to_le_bytes());

        let entry = |tag: u16, typ: u16, count: u32, value: u32| -> Vec<u8> {
            let mut bytes = Vec::with_capacity(12);
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&typ.to_le_bytes());
            bytes.extend_from_slice(&count.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes
        };

        data.extend_from_slice(&ifd0_entries.to_le_bytes());
        data.extend_from_slice(&entry(0x010F, 2, make.len() as u32, make_off as u32));
        data.extend_from_slice(&entry(0x0110, 2, model.len() as u32, model_off as u32));
        data.extend_from_slice(&entry(0x8769, 4, 1, exif_ifd_offset as u32));
        data.extend_from_slice(&entry(0x8825, 4, 1, gps_ifd_offset as u32));
        data.extend_from_slice(&0u32.to_le_bytes());

        data.extend_from_slice(&exif_entries.to_le_bytes());
        data.extend_from_slice(&entry(0x9003, 2, datetime.len() as u32, datetime_off as u32));
        data.extend_from_slice(&0u32.to_le_bytes());

        data.extend_from_slice(&gps_entries.to_le_bytes());
        data.extend_from_slice(&entry(0x0001, 2, 2, u32::from_le_bytes([b'N', 0, 0, 0])));
        data.extend_from_slice(&entry(0x0002, 5, 3, lat_arr_off as u32));
        data.extend_from_slice(&entry(0x0003, 2, 2, u32::from_le_bytes([b'E', 0, 0, 0])));
        data.extend_from_slice(&entry(0x0004, 5, 3, lon_arr_off as u32));
        data.extend_from_slice(&0u32.to_le_bytes());

        data.extend_from_slice(make);
        data.extend_from_slice(model);
        data.extend_from_slice(datetime);
        for (num, den) in [(55u32, 1u32), (45, 1), (30, 1)] {
            data.extend_from_slice(&num.to_le_bytes());
            data.extend_from_slice(&den.to_le_bytes());
        }
        for (num, den) in [(37u32, 1u32), (37, 1), (15, 1)] {
            data.extend_from_slice(&num.to_le_bytes());
            data.extend_from_slice(&den.to_le_bytes());
        }

        let mut jpeg = Vec::new();
        jpeg.extend_from_slice(&[0xFF, 0xD8]);
        jpeg.extend_from_slice(&[0xFF, 0xE1]);
        let segment_len = (2 + 6 + data.len()) as u16;
        jpeg.extend_from_slice(&segment_len.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&data);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);

        (data, jpeg)
    }

    #[test]
    fn extracts_gps_timestamp_and_camera_from_exif() -> Result<(), AppError> {
        let (tiff, jpeg) = build_exif_bytes();
        let info = extract_exif_from_tiff_bytes(&tiff)?;
        let container_info = extract_exif(&jpeg);
        assert!(container_info.lat.is_some());
        let lat = info.lat.ok_or_else(|| AppError::Exif("missing latitude".to_string()))?;
        let lon = info.lon.ok_or_else(|| AppError::Exif("missing longitude".to_string()))?;
        assert!((lat - (55.0 + 45.0 / 60.0 + 30.0 / 3600.0)).abs() < 1e-6);
        assert!((lon - (37.0 + 37.0 / 60.0 + 15.0 / 3600.0)).abs() < 1e-6);
        assert_eq!(info.taken_at.as_deref(), Some("2024-05-17T12:34:56"));
        assert_eq!(info.camera.as_deref(), Some("TestCam Model X"));
        Ok(())
    }

    #[test]
    fn haversine_distance_is_accurate_for_nearby_points() {
        let distance = haversine_distance_meters(55.7558, 37.6173, 55.7580, 37.6173);
        assert!(distance > 200.0 && distance < 300.0);
    }
}
