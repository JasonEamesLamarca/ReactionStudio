//! Windows stage: a child window at the top of the app window, painted with GDI from the latest
//! `BgraFrame` on a 16 ms timer (ADR-0005). The webview is moved below it, the way the Linux vbox
//! stacks the drawing area above the webview.
//!
//! wry subclasses the app window and, on `WM_SIZE`, stretches the webview over the whole client
//! area. Our subclass is installed later, so it runs first: it lets wry finish, then puts the
//! stage and the webview back in place.
use super::Stage;
use rs_media::slot::BgraFrame;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BLACK_BRUSH, BeginPaint, BitBlt, COLORONCOLOR, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FillRect, GetStockObject, HBRUSH,
    InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject, SetStretchBltMode, StretchDIBits,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, IDC_ARROW, KillTimer,
    LoadCursorW, RegisterClassW, SIZE_MINIMIZED, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_NCDESTROY, WM_PAINT, WM_SIZE, WM_TIMER,
    WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS, WS_VISIBLE,
};

/// Repaint interval; frames arriving faster than this are dropped by the slot. Windows rounds a
/// timer up to the system tick (15.6 ms by default): asking for 16 ms gives 31 ms (32 Hz), asking
/// for 10 ms (USER_TIMER_MINIMUM) gives one tick (64 Hz).
const TICK_MS: u32 = 10;
const TIMER_ID: usize = 1;
/// Our subclass of the app window ("RSTG").
const SUBCLASS_ID: usize = 0x5253_5447;

/// Everything the window procedures need. Owned by the stage window (`GWLP_USERDATA`), freed on
/// `WM_NCDESTROY`; only ever touched on the UI thread.
struct State {
    stage: Stage,
    /// The app window.
    parent: HWND,
    /// The stage window.
    child: HWND,
    /// The window that hosts the webview (wry's container, or the app window itself).
    host: HWND,
    controller: ICoreWebView2Controller,
    /// The last frame painted, kept to repaint when no new frame came.
    last: Option<BgraFrame>,
    shown: bool,
    /// The webview height (physical px) the last layout used.
    panel_px: i32,
    #[cfg(feature = "selftest")]
    ticks: u32,
}

pub(super) fn attach<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    stage: &Stage,
) -> tauri::Result<()> {
    // HWNDs are not Send: carry the address across to the UI-thread closure
    let parent = window.hwnd()?.0 as isize;
    let stage = stage.clone();
    window.with_webview(move |wv| {
        // SAFETY: runs on the UI thread that owns `parent`; `parent` is the live app window.
        if let Err(e) = unsafe { create(parent as HWND, wv.controller(), stage) } {
            eprintln!("stage: {e}");
        }
    })
}

/// Create the stage window, subclass the app window and start the repaint timer.
unsafe fn create(parent: HWND, controller: ICoreWebView2Controller, stage: Stage) -> Result<(), String> {
    let mut host = ::windows::Win32::Foundation::HWND::default();
    unsafe { controller.ParentWindow(&mut host) }.map_err(|e| format!("webview host window: {e}"))?;
    let name: Vec<u16> = "ReactionStudioStage".encode_utf16().chain([0]).collect();
    let state = unsafe {
        let hinst = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(stage_proc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = name.as_ptr();
        // 0 when the class exists already (a second window): CreateWindowExW below still works
        RegisterClassW(&wc);
        let child = CreateWindowExW(
            0,
            name.as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            hinst,
            null(),
        );
        if child.is_null() {
            return Err(format!("CreateWindowExW: {}", std::io::Error::last_os_error()));
        }
        let shown = stage.visible.load(Ordering::Relaxed);
        Box::into_raw(Box::new(State {
            stage,
            parent,
            child,
            host: host.0,
            controller,
            last: None,
            shown,
            panel_px: 0,
            #[cfg(feature = "selftest")]
            ticks: 0,
        }))
    };
    // SAFETY: `state` is a live allocation owned by the stage window from here on.
    unsafe {
        let child = (*state).child;
        SetWindowLongPtrW(child, GWLP_USERDATA, state as isize);
        if SetWindowSubclass(parent, Some(parent_proc), SUBCLASS_ID, state as usize) == 0 {
            return Err("SetWindowSubclass failed".into());
        }
        SetTimer(child, TIMER_ID, TICK_MS, None);
        layout(&mut *state);
    }
    Ok(())
}

/// The webview height the UI asked for, in physical pixels (0 = not reported yet).
/// Read at the window's current DPI on every tick, so moving to a monitor with another scale
/// lays the window out again.
fn panel_px(st: &State) -> i32 {
    // SAFETY: `parent` is the app's live top-level window (owned by tao for the app's lifetime).
    let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(st.parent) };
    super::geometry::panel_physical(
        st.stage.panel_css.load(Ordering::Relaxed),
        dpi,
        st.stage.scale_milli.load(Ordering::Relaxed),
    )
}

/// Put the stage at the top of the app window and the webview below it (the webview takes the
/// whole window while the stage is hidden).
unsafe fn layout(st: &mut State) {
    unsafe {
        let mut rc: RECT = zeroed();
        GetClientRect(st.parent, &mut rc);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        st.panel_px = panel_px(st);
        let top = if st.shown {
            super::geometry::split(h, st.panel_px)
        } else {
            0
        };
        SetWindowPos(st.child, null_mut(), 0, 0, w, top, SWP_NOZORDER | SWP_NOACTIVATE);
        ShowWindow(st.child, if st.shown { SW_SHOWNA } else { SW_HIDE });
        let bounds = if st.host == st.parent {
            ::windows::Win32::Foundation::RECT {
                left: 0,
                top,
                right: w,
                bottom: h,
            }
        } else {
            // the controller's bounds are relative to its host window
            SetWindowPos(
                st.host,
                null_mut(),
                0,
                top,
                w,
                h - top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ::windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h - top,
            }
        };
        if let Err(e) = st.controller.SetBounds(bounds) {
            eprintln!("stage: webview bounds: {e}");
        }
        st.stage.area_height.store(top, Ordering::Relaxed);
        // the picture is scaled to the area: paint it again at the new size
        InvalidateRect(st.child, null(), 0);
    }
}

unsafe extern "system" fn parent_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the State the stage window owns; the subclass is removed before it is
    // freed. Both run on the UI thread.
    unsafe {
        let r = DefSubclassProc(hwnd, msg, wparam, lparam);
        if msg == WM_SIZE && wparam != SIZE_MINIMIZED as usize {
            layout(&mut *(data as *mut State));
        }
        r
    }
}

unsafe extern "system" fn stage_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA holds our State (or 0 before `create` stored it / after it was freed).
    unsafe {
        let st = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if st.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match msg {
            WM_TIMER if wparam == TIMER_ID => {
                tick(&mut *st);
                0
            }
            WM_PAINT => {
                paint(&mut *st);
                0
            }
            // paint covers every pixel: no background erase, no flicker
            WM_ERASEBKGND => 1,
            WM_NCDESTROY => {
                KillTimer(hwnd, TIMER_ID);
                RemoveWindowSubclass((*st).parent, Some(parent_proc), SUBCLASS_ID);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(st));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe fn tick(st: &mut State) {
    let show = st.stage.visible.load(Ordering::Relaxed);
    unsafe {
        if show != st.shown || panel_px(st) != st.panel_px {
            st.shown = show;
            layout(st);
        }
        // only when a frame arrived: Windows sends WM_PAINT itself when the window is uncovered or resized
        if st.shown && st.stage.slot().has_pending() {
            InvalidateRect(st.child, null(), 0);
        }
    }
    #[cfg(feature = "selftest")]
    {
        st.ticks += 1;
        if st.ticks.is_multiple_of(30) {
            *st.stage.center_rgb.lock().unwrap() = unsafe { read_center(st.child) };
            *st.stage.webview_y.lock().unwrap() = unsafe { webview_top(st) };
        }
    }
}

/// Paint the newest frame (or the last one again), letterboxed on black, through an off-screen
/// bitmap.
unsafe fn paint(st: &mut State) {
    if let Some(f) = st.stage.slot().take_latest() {
        st.last = Some(f);
        st.stage.painted.fetch_add(1, Ordering::Relaxed);
    }
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let hdc = BeginPaint(st.child, &mut ps);
        let mut rc: RECT = zeroed();
        GetClientRect(st.child, &mut rc);
        let (w, h) = (rc.right, rc.bottom);
        if !hdc.is_null() && w > 0 && h > 0 {
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp);
            FillRect(mem, &rc, GetStockObject(BLACK_BRUSH) as HBRUSH);
            if let Some(f) = &st.last {
                let (x, y, dw, dh) = super::geometry::fit((f.width, f.height), (w, h));
                let mut bmi: BITMAPINFO = zeroed();
                bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                // rows are `stride` bytes apart; the picture is the first `width` pixels of each
                bmi.bmiHeader.biWidth = (f.stride / 4) as i32;
                // negative: rows run top to bottom
                bmi.bmiHeader.biHeight = -(f.height as i32);
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                // biCompression stays 0 (BI_RGB): B, G, R, unused — the BgraFrame byte order
                SetStretchBltMode(mem, COLORONCOLOR);
                StretchDIBits(
                    mem,
                    x,
                    y,
                    dw,
                    dh,
                    0,
                    0,
                    f.width as i32,
                    f.height as i32,
                    f.data.as_ptr().cast(),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
        EndPaint(st.child, &ps);
    }
}

/// Read back the on-screen centre pixel of the stage.
#[cfg(feature = "selftest")]
unsafe fn read_center(child: HWND) -> Option<[u8; 3]> {
    use windows_sys::Win32::Graphics::Gdi::{CLR_INVALID, GetDC, GetPixel, ReleaseDC};
    unsafe {
        let mut rc: RECT = zeroed();
        GetClientRect(child, &mut rc);
        let dc = GetDC(child);
        if dc.is_null() {
            return None;
        }
        let c = GetPixel(dc, rc.right / 2, rc.bottom / 2);
        ReleaseDC(child, dc);
        if c == CLR_INVALID {
            return None;
        }
        Some([
            (c & 0xff) as u8,
            ((c >> 8) & 0xff) as u8,
            ((c >> 16) & 0xff) as u8,
        ])
    }
}

/// Top of the webview in the app window's client area: its host window's offset plus the
/// controller's bounds inside that host.
#[cfg(feature = "selftest")]
unsafe fn webview_top(st: &State) -> Option<i32> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let mut bounds = ::windows::Win32::Foundation::RECT::default();
        st.controller.Bounds(&mut bounds).ok()?;
        if st.host == st.parent {
            return Some(bounds.top);
        }
        let mut r: RECT = zeroed();
        if GetWindowRect(st.host, &mut r) == 0 {
            return None;
        }
        let mut p = POINT { x: r.left, y: r.top };
        ScreenToClient(st.parent, &mut p);
        Some(p.y + bounds.top)
    }
}
