//! Linux stage: a `gtk::DrawingArea` packed between the menu bar and the webview in the window's
//! default vbox,
//! painted with cairo from the latest `BgraFrame` (ADR-0005).
use super::Stage;
use gtk::prelude::*;
use gtk::{cairo, glib};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Repaint interval; frames arriving faster than this are dropped by the slot.
const TICK: Duration = Duration::from_millis(16);

pub(super) fn attach<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    stage: &Stage,
) -> tauri::Result<()> {
    let vbox = window.default_vbox()?;
    let area = gtk::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_size_request(320, 180);
    vbox.pack_start(&area, true, true, 0);
    // below the menu bar, which muda packs first (index 0), above the webview
    let below_menu = vbox
        .children()
        .iter()
        .take_while(|c| c.is::<gtk::MenuBar>())
        .count();
    vbox.reorder_child(&area, below_menu as i32);
    area.show();

    let last: Rc<RefCell<Option<cairo::ImageSurface>>> = Rc::new(RefCell::new(None));
    let (slot, painted, height) = (stage.slot(), stage.painted.clone(), stage.area_height.clone());
    let visible = stage.visible.clone();
    area.connect_draw(move |w, cr| {
        if let Some(f) = slot.take_latest() {
            match cairo::ImageSurface::create_for_data(
                f.data,
                cairo::Format::ARgb32,
                f.width as i32,
                f.height as i32,
                f.stride as i32,
            ) {
                Ok(s) => {
                    *last.borrow_mut() = Some(s);
                    painted.fetch_add(1, Ordering::Relaxed);
                }
                Err(e) => eprintln!("stage: bad frame: {e}"),
            }
        }
        height.store(w.allocated_height(), Ordering::Relaxed);
        cr.set_source_rgb(0.0, 0.0, 0.0);
        let _ = cr.paint();
        if let Some(s) = last.borrow().as_ref() {
            let (sw, sh) = (s.width() as f64, s.height() as f64);
            let (x, y, dw, dh) = super::geometry::fit(
                (s.width() as u32, s.height() as u32),
                (w.allocated_width(), w.allocated_height()),
            );
            let _ = cr.save();
            cr.translate(x as f64, y as f64);
            cr.scale(dw as f64 / sw, dh as f64 / sh);
            if cr.set_source_surface(s, 0.0, 0.0).is_ok() {
                let _ = cr.paint();
            }
            let _ = cr.restore();
        }
        glib::Propagation::Stop
    });

    #[cfg(feature = "selftest")]
    let (center, mut ticks) = (stage.center_rgb.clone(), 0u32);
    let panel = stage.panel_css.clone();
    let mut applied: Option<(bool, i32, i32)> = None;
    glib::timeout_add_local(TICK, move || {
        let show = visible.load(Ordering::Relaxed);
        if area.is_visible() != show {
            area.set_visible(show);
        }
        // Layout A: the webview keeps the height the UI asks for and the stage takes the rest
        let want = (show, panel.load(Ordering::Relaxed), vbox.allocated_height());
        if applied != Some(want) {
            applied = Some(want);
            size_webview(&vbox, &area, want.0, want.1);
        }
        area.queue_draw();
        #[cfg(feature = "selftest")]
        {
            ticks += 1;
            if ticks % 30 == 0 {
                *center.lock().unwrap() = read_center(&area);
            }
        }
        glib::ControlFlow::Continue
    });
    Ok(())
}

/// Pack the webview (every child of the window box but the menu bar and the stage) to the
/// height the UI asked for while the stage shows; otherwise let it fill the window as before.
/// GTK sizes are logical pixels, the same as the webview's CSS pixels.
fn size_webview(vbox: &gtk::Box, area: &gtk::DrawingArea, show: bool, panel_css: i32) {
    let menu: i32 = vbox
        .children()
        .iter()
        .filter(|c| c.is::<gtk::MenuBar>())
        .map(|c| c.allocated_height())
        .sum();
    let client = vbox.allocated_height() - menu;
    let sized = show && panel_css > 0;
    let height = if sized {
        client - super::geometry::split(client, panel_css)
    } else {
        -1
    };
    for c in vbox.children() {
        if c.is::<gtk::MenuBar>() || c == *area.upcast_ref::<gtk::Widget>() {
            continue;
        }
        vbox.set_child_packing(&c, !sized, true, 0, gtk::PackType::Start);
        c.set_size_request(-1, height.max(-1));
    }
}

/// Read back the on-screen centre pixel of the area.
#[cfg(feature = "selftest")]
fn read_center(area: &gtk::DrawingArea) -> Option<[u8; 3]> {
    use gtk::gdk::prelude::*;
    let win = area.window()?;
    let (w, h) = (area.allocated_width(), area.allocated_height());
    let pb = win.pixbuf(w / 2, h / 2, 1, 1)?;
    let px = pb.read_pixel_bytes();
    Some([px[0], px[1], px[2]])
}
