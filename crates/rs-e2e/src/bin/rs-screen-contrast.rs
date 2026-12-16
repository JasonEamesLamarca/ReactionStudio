//! `rs-screen-contrast`: print the grey-level standard deviation (0..1) of the top quarter of the
//! primary screen, where the app's stage is. Windows only (GDI); the Linux end-to-end test uses
//! ImageMagick on the X display instead. The WebDriver screenshot cannot be used: the stage is a
//! native child window, not part of the web page.

#[cfg(windows)]
fn top_quarter_bgra() -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: plain GDI calls on handles created and released here.
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN) / 4);
        if w <= 0 || h <= 0 {
            return Err("no screen".into());
        }
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return Err("GetDC failed".into());
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp as _);
        let copied = BitBlt(mem, 0, 0, w, h, screen, 0, 0, SRCCOPY);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // top-down
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut px = vec![0u8; (w * h * 4) as usize];
        SelectObject(mem, old);
        let lines = GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            px.as_mut_ptr() as _,
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bmp as _);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        if copied == 0 || lines != h {
            return Err(format!(
                "screen copy failed (BitBlt {copied}, lines {lines} of {h})"
            ));
        }
        Ok(px)
    }
}

#[cfg(not(windows))]
fn top_quarter_bgra() -> Result<Vec<u8>, String> {
    Err("Windows only (on Linux the test uses ImageMagick)".into())
}

fn main() {
    match top_quarter_bgra() {
        Ok(px) => println!("{}", rs_e2e::grey_stddev(&px)),
        Err(e) => {
            eprintln!("rs-screen-contrast: {e}");
            std::process::exit(1);
        }
    }
}
