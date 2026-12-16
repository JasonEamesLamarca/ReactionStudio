//! Real capture devices: camera through libavdevice, microphone through cpal, both stamped on
//! the session clock.
pub mod camera;
pub mod devices;
pub mod mic;
pub mod timing;

pub use camera::{CameraBackend, CameraCapture, CameraSpec};
pub use devices::{CameraInfo, MicInfo, camera_spec, list_cameras, list_mics};
pub use mic::{Meter, MicCapture, MicSpec, TEST_MIC};
pub use timing::Mapper;
