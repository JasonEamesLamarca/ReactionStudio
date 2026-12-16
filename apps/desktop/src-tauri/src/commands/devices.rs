//! Cameras and microphones.
use crate::state::{ApiResult, AppState};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraFormat {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraDto {
    pub id: String,
    pub name: String,
    pub formats: Vec<CameraFormat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MicDto {
    pub id: String,
    pub name: String,
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicesDto {
    pub cameras: Vec<CameraDto>,
    pub mics: Vec<MicDto>,
    /// Devices that could not be listed, as messages.
    pub warnings: Vec<String>,
}

/// The cameras found, then a test pattern (id `test`) that works without a camera; the
/// microphones found.
pub fn devices_list(_st: &AppState) -> ApiResult<DevicesDto> {
    let mut warnings = Vec::new();
    let mut cameras: Vec<CameraDto> = rs_capture::list_cameras()
        .unwrap_or_else(|e| {
            warnings.push(format!("cameras not listed: {e}"));
            Vec::new()
        })
        .into_iter()
        .map(|c| CameraDto {
            id: c.id,
            name: c.name,
            formats: c
                .formats
                .iter()
                .map(|f| CameraFormat {
                    width: f.width,
                    height: f.height,
                    fps: f.fps.0 as f64 / f.fps.1.max(1) as f64,
                })
                .collect(),
        })
        .collect();
    cameras.push(CameraDto {
        id: "test".into(),
        name: "Test pattern".into(),
        formats: vec![CameraFormat {
            width: 640,
            height: 360,
            fps: 30.0,
        }],
    });
    let mics = rs_capture::list_mics()
        .unwrap_or_else(|e| {
            warnings.push(format!("microphones not listed: {e}"));
            Vec::new()
        })
        .into_iter()
        .map(|m| MicDto {
            id: m.id,
            name: m.name,
            default: m.default,
        })
        .collect();
    Ok(DevicesDto {
        cameras,
        mics,
        warnings,
    })
}
