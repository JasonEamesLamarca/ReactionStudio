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

/// How often a new frame is looked for; frames arriving faster than this are dropped by the
/// slot. The area is repainted only when one arrived (GTK repaints it itself when it is exposed
/// or resized): repainting on every tick kept one processor core busy with nothing to show.
/// Half a 60 Hz frame, so a frame that just missed one look is still painted in time.
const TICK: Duration = Duration::from_millis(8);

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
    let pending = stage.slot();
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
    // Layout A: once GTK has laid the window box out, the webview gets the height the page asked
    // for and the stage the rest. Not through size requests: WebKitGTK reports the page's
    // content height as its natural height, and GTK hands natural heights out before it
    // stretches anything, so the webview would keep most of the window.
    let panel = stage.panel_css.clone();
    {
        let (area, panel) = (area.clone(), panel.clone());
        vbox.connect_size_allocate(move |vbox, alloc| {
            split_allocation(vbox, &area, alloc, panel.load(Ordering::Relaxed))
        });
    }
    let mut applied = (false, 0);
    let mut painted_size = (0, 0);
    let tick_height = stage.area_height.clone();
    glib::timeout_add_local(TICK, move || {
        let show = visible.load(Ordering::Relaxed);
        if area.is_visible() != show {
            area.set_visible(show);
        }
        let want = (show, panel.load(Ordering::Relaxed));
        if applied != want {
            applied = want;
            vbox.queue_resize();
        }
        // a new size also needs a repaint (the picture is scaled to the area), and the height
        // is reported from here so it is right even before that repaint happens
        let size = (area.allocated_width(), area.allocated_height());
        tick_height.store(size.1, Ordering::Relaxed);
        if show && (pending.has_pending() || size != painted_size) {
            painted_size = size;
            area.queue_draw();
        }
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

/// Give the stage and the webview below it their Layout A heights inside the box's allocation
/// (runs after GtkBox laid its children out). Nothing to do while the stage is hidden or the page
/// has not reported a height: GtkBox's own layout stands.
fn split_allocation(vbox: &gtk::Box, area: &gtk::DrawingArea, alloc: &gtk::Allocation, panel_css: i32) {
    if panel_css <= 0 || !area.is_visible() {
        return;
    }
    let top = area.allocation();
    let bottom = alloc.y() + alloc.height();
    let client = bottom - top.y();
    let stage_h = super::geometry::split(client, panel_css);
    area.size_allocate(&gtk::Allocation::new(top.x(), top.y(), top.width(), stage_h));
    for c in vbox.children() {
        if c.is::<gtk::MenuBar>() || c == *area.upcast_ref::<gtk::Widget>() || !c.is_visible() {
            continue;
        }
        let y = top.y() + stage_h;
        c.size_allocate(&gtk::Allocation::new(top.x(), y, top.width(), bottom - y));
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
