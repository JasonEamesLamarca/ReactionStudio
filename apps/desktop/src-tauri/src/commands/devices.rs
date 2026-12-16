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

/// The cameras and microphones found; with test devices on (`RS_TEST_DEVICES=1`), a test pattern
/// camera (id `test`) after the real ones.
pub fn devices_list(st: &AppState) -> ApiResult<DevicesDto> {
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
    if st.inner.cfg.test_devices {
        cameras.push(test_camera());
        cameras.push(CameraDto {
            id: super::record::BARCODE_CAMERA.into(),
            name: "Test barcode (sync tests)".into(),
            formats: vec![CameraFormat {
                width: 640,
                height: 360,
                fps: 30.0,
            }],
        });
    }
    let mut mics: Vec<MicDto> = rs_capture::list_mics()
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
    if st.inner.cfg.test_devices {
        mics.push(MicDto {
            id: rs_capture::TEST_MIC.into(),
            name: "Test tone (1 kHz)".into(),
            default: false,
        });
    }
    Ok(DevicesDto {
        cameras,
        mics,
        warnings,
    })
}

fn test_camera() -> CameraDto {
    CameraDto {
        id: "test".into(),
        name: "Test pattern".into(),
        formats: vec![CameraFormat {
            width: 640,
            height: 360,
            fps: 30.0,
        }],
    }
}
