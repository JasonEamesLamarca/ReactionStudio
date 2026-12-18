//! VA-API frame upload for `h264_vaapi`: a device on a DRM render node and an NV12 surface pool.
use crate::fferr;
use ff::ffi;
use ff::frame;
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use std::ffi::CString;
use std::ptr;

pub struct Upload {
    device: *mut ffi::AVBufferRef,
    frames: *mut ffi::AVBufferRef,
}

// SAFETY: the buffers are reference-counted FFmpeg objects used from one thread at a time.
unsafe impl Send for Upload {}

fn check(r: i32) -> Result<()> {
    if r < 0 {
        Err(fferr(ff::Error::from(r)))
    } else {
        Ok(())
    }
}

impl Upload {
    pub fn new(device: &str, w: u32, h: u32) -> Result<Upload> {
        let path = CString::new(device).map_err(|_| Error::InvalidInput(device.into()))?;
        let mut u = Upload {
            device: ptr::null_mut(),
            frames: ptr::null_mut(),
        };
        // SAFETY: FFmpeg C API; every pointer is checked, and Drop releases what was created.
        unsafe {
            check(ffi::av_hwdevice_ctx_create(
                &mut u.device,
                ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
                path.as_ptr(),
                ptr::null_mut(),
                0,
            ))?;
            u.frames = ffi::av_hwframe_ctx_alloc(u.device);
            if u.frames.is_null() {
                return Err(Error::Media("av_hwframe_ctx_alloc failed".into()));
            }
            let fc = (*u.frames).data as *mut ffi::AVHWFramesContext;
            (*fc).format = ffi::AVPixelFormat::AV_PIX_FMT_VAAPI;
            (*fc).sw_format = ffi::AVPixelFormat::AV_PIX_FMT_NV12;
            (*fc).width = w as i32;
            (*fc).height = h as i32;
            (*fc).initial_pool_size = 20;
            check(ffi::av_hwframe_ctx_init(u.frames))?;
        }
        Ok(u)
    }

    /// Give the (unopened) encoder context its own reference to the surface pool.
    ///
    /// # Safety
    /// `ctx` must be a valid, not yet opened `AVCodecContext`.
    pub unsafe fn attach(&self, ctx: *mut ffi::AVCodecContext) {
        unsafe { (*ctx).hw_frames_ctx = ffi::av_buffer_ref(self.frames) };
    }

    /// Copy an NV12 frame into a new GPU surface (same pts).
    pub fn upload(&self, sw: &frame::Video) -> Result<frame::Video> {
        let mut hw = frame::Video::empty();
        // SAFETY: `hw` is a fresh AVFrame; `frames` is an initialised pool.
        unsafe {
            check(ffi::av_hwframe_get_buffer(self.frames, hw.as_mut_ptr(), 0))?;
            check(ffi::av_hwframe_transfer_data(hw.as_mut_ptr(), sw.as_ptr(), 0))?;
        }
        hw.set_pts(sw.pts());
        Ok(hw)
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        // SAFETY: unref of null is a no-op.
        unsafe {
            ffi::av_buffer_unref(&mut self.frames);
            ffi::av_buffer_unref(&mut self.device);
        }
    }
}
