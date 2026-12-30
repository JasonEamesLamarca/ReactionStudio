//! Exports: the three audio tracks, `reaction.mp4` and `combined.mp4`.
pub mod audio;
pub mod burn;
pub mod layout;
pub mod mux;
pub mod pcm;
pub mod subs;
pub mod video;

use audio::{MixSettings, RATE, render_commentary, render_tracks};
use ff::Rational;
use ffmpeg_next as ff;
use layout::{Geometry, Layout, PipPlan, filter_spec, fit, pip_plan};
use mux::{AudioOut, open_output, tag_stream, write_header};
use rs_core::time::Ns;
use rs_core::{CancelToken, Error, Result};
use rs_media::MediaSource;
use rs_media::encode;
use rs_media::hwenc::{Quality, VideoEnc};
use rs_session::record::SessionDir;
use rs_session::timeline::CompositeTimeline;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use video::{Compositor, VideoCursor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Container {
    Mp4,
    Mkv,
}

impl Container {
    fn format_name(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "matroska",
        }
    }
}

/// x264 presets, fastest first.
pub const PRESETS: [&str; 9] = [
    "ultrafast",
    "superfast",
    "veryfast",
    "faster",
    "fast",
    "medium",
    "slow",
    "slower",
    "veryslow",
];

/// Which video encoder export uses (ADR-0008).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EncoderChoice {
    /// The first hardware encoder that works on this machine, else libx264.
    #[default]
    Auto,
    /// libx264.
    Software,
    /// An FFmpeg encoder name from `rs_media::hwenc::candidates()`.
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSettings {
    pub container: Container,
    pub crf: u8,
    pub preset: String,
    pub max_height: Option<u32>,
    pub layout: Layout,
    pub mix: MixSettings,
    #[serde(default)]
    pub encoder: EncoderChoice,
    /// Paint the subtitles into the picture instead of adding them as a track the player draws
    /// (for players that draw a subtitle track badly). The picture then always shows them.
    #[serde(default)]
    pub burn_subtitles: bool,
    /// How the subtitle track is tagged and styled; set per render, never stored.
    #[serde(skip)]
    pub subtitles: SubtitleMeta,
}

/// The subtitle track's language tag and ASS style header (see `rs_subtitles::style`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubtitleMeta {
    /// ISO 639-2 code; `und` when `None`.
    pub language: Option<String>,
    /// The ASS script header the encoder derives its default style from; the Plan 3 header when
    /// `None`.
    pub ass_header: Option<String>,
    /// The same style for subtitles painted into the picture (`ExportSettings::burn_subtitles`);
    /// the default style when `None`.
    pub burn: Option<burn::BurnStyle>,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            container: Container::Mp4,
            crf: 20,
            preset: "medium".into(),
            max_height: None,
            layout: Layout::default(),
            mix: MixSettings::default(),
            encoder: EncoderChoice::default(),
            burn_subtitles: false,
            subtitles: SubtitleMeta::default(),
        }
    }
}

/// What the user must be told about the export (spec §13).
#[derive(Debug, Clone, PartialEq)]
pub struct ExportReport {
    pub reencoded: bool,
    pub downscaled_from: Option<(u32, u32)>,
    pub warnings: Vec<String>,
    /// The video encoder that wrote the file.
    pub encoder: String,
}

/// The encoder to try first for `c`, and a warning when a named encoder cannot be used here.
fn pick_encoder(c: &EncoderChoice) -> (String, Option<String>) {
    use rs_media::hwenc::{SOFTWARE, probe, usable};
    match c {
        EncoderChoice::Software => (SOFTWARE.into(), None),
        EncoderChoice::Auto => (
            probe()
                .iter()
                .find(|e| e.usable)
                .map_or(SOFTWARE, |e| e.name)
                .into(),
            None,
        ),
        EncoderChoice::Named(n) if usable(n) => (n.clone(), None),
        EncoderChoice::Named(n) => {
            let why = probe()
                .iter()
                .find(|e| e.name == n)
                .map_or("unknown encoder".to_string(), |e| e.detail.clone());
            (
                SOFTWARE.into(),
                Some(format!(
                    "video encoder {n} is not usable on this machine ({why}); used {SOFTWARE}"
                )),
            )
        }
    }
}

/// Run `f` with the chosen encoder; when a hardware encoder fails, run it again with libx264
/// (spec §15: reliable CPU fallback). Cancellation is never retried.
fn with_encoder(c: &EncoderChoice, mut f: impl FnMut(&str) -> Result<ExportReport>) -> Result<ExportReport> {
    use rs_media::hwenc::SOFTWARE;
    let (name, warn) = pick_encoder(c);
    let mut pre: Vec<String> = warn.into_iter().collect();
    let r = match f(&name) {
        Err(e) if name != SOFTWARE && !matches!(e, Error::Cancelled) => {
            pre.push(format!(
                "video encoder {name} failed ({e}); exported again with {SOFTWARE}"
            ));
            f(SOFTWARE)
        }
        r => r,
    };
    r.map(|mut r| {
        pre.append(&mut r.warnings);
        r.warnings = pre;
        r
    })
}

/// Temp output `<out>.tmp-<uuid>` plus a scratch directory; both removed unless committed.
struct Staging {
    tmp: PathBuf,
    dir: PathBuf,
    out: PathBuf,
    done: bool,
}

impl Staging {
    fn new(out: &Path) -> Result<Staging> {
        let name = out
            .file_name()
            .ok_or_else(|| Error::InvalidInput(format!("output path {} has no file name", out.display())))?
            .to_string_lossy()
            .into_owned();
        let id = uuid::Uuid::new_v4();
        let parent = out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let tmp = parent.join(format!("{name}.tmp-{id}"));
        let dir = parent.join(format!("{name}.tmp-{id}.d"));
        std::fs::create_dir(&dir)?;
        Ok(Staging {
            tmp,
            dir,
            out: out.to_path_buf(),
            done: false,
        })
    }

    fn commit(mut self) -> Result<()> {
        std::fs::rename(&self.tmp, &self.out)?;
        self.done = true;
        let _ = std::fs::remove_dir_all(&self.dir);
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.tmp);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn at(t: Ns) -> i64 {
    (t.0 as i128 * RATE as i128 / 1_000_000_000) as i64
}

/// Session time shown at output time `t`.
fn output_to_session(tl: &CompositeTimeline, t: Ns) -> Ns {
    let seg = tl
        .segments
        .iter()
        .find(|s| s.out_start <= t && t < s.out_end)
        .or(tl.segments.last());
    match seg {
        Some(s) => s.session_start + (t - s.out_start),
        None => t,
    }
}

fn sane_fps(f: Option<(u32, u32)>) -> (u32, u32) {
    match f {
        Some((n, d)) if d > 0 && n > 0 && (n as f64 / d as f64) <= 120.0 => (n, d),
        _ => (30, 1),
    }
}

fn frame_time(k: i64, fps: (u32, u32)) -> Ns {
    Ns((k as i128 * 1_000_000_000 * fps.1 as i128 / fps.0 as i128) as i64)
}

fn quality(s: &ExportSettings) -> Quality {
    Quality {
        crf: s.crf,
        preset: s.preset.clone(),
    }
}

/// Drives the video encoder and the audio tracks in output order.
struct Writer {
    octx: ff::format::context::Output,
    venc: VideoEnc,
    vos: encode::OutStream,
    fps: (u32, u32),
    audio: Vec<AudioOut>,
    subs: Option<subs::SubtitleOut>,
    /// Subtitles painted onto each frame before it is encoded.
    burn: Option<burn::Burner>,
    frames_out: i64,
}

impl Writer {
    fn put(&mut self, mut f: ff::frame::Video) -> Result<()> {
        f.set_pts(Some(self.frames_out));
        f.set_kind(ff::picture::Type::None);
        if let Some(b) = &mut self.burn {
            b.apply(&mut f, frame_time(self.frames_out, self.fps).0 / 1_000_000)?;
        }
        self.venc.encode(&mut self.octx, &self.vos, Some(&f))?;
        self.frames_out += 1;
        let upto = at(frame_time(self.frames_out, self.fps));
        for a in &mut self.audio {
            a.write_until(upto, &mut self.octx)?;
        }
        if let Some(sub) = &mut self.subs {
            let ms = frame_time(self.frames_out, self.fps).0 / 1_000_000;
            sub.write_until(ms, &mut self.octx)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.venc.encode(&mut self.octx, &self.vos, None)?;
        for a in &mut self.audio {
            a.finish(&mut self.octx)?;
        }
        if let Some(sub) = &mut self.subs {
            sub.finish(&mut self.octx)?;
        }
        self.octx.write_trailer().map_err(|e| Error::Media(e.to_string()))
    }
}

/// The commentary's language (ISO 639-2) from the subtitle metadata, else `und`.
fn voice_language(s: &ExportSettings) -> &str {
    s.subtitles.language.as_deref().unwrap_or("und")
}

#[allow(clippy::too_many_arguments)]
fn open_writer(
    tmp: &Path,
    s: &ExportSettings,
    encoder: &str,
    size: (u32, u32),
    fps: (u32, u32),
    tracks: &[(&Path, &str, bool, &str)],
    total_samples: i64,
    subtitles: Option<&Path>,
) -> Result<Writer> {
    let container = s.container.format_name();
    let mut octx = open_output(tmp, container)?;
    let tb = Rational(fps.1 as i32, fps.0 as i32);
    let (venc, vos) = VideoEnc::open(&mut octx, encoder, size.0, size.1, tb, tb.invert(), &quality(s))?;
    tag_stream(&mut octx, vos.index, "Video", true, "und")?;
    let mut audio = Vec::new();
    for (p, title, default, language) in tracks {
        audio.push(AudioOut::new(
            &mut octx,
            p,
            RATE,
            total_samples,
            title,
            *default,
            language,
        )?);
    }
    // painted into the picture, or a track the player draws: never both (they would show twice)
    let burn = match subtitles {
        Some(p) if s.burn_subtitles => Some(burn::Burner::new(
            p,
            &s.subtitles.burn.clone().unwrap_or_default(),
        )?),
        _ => None,
    };
    let subs = subtitles
        .filter(|_| burn.is_none())
        .map(|p| subs::SubtitleOut::new(&mut octx, p, container, &s.subtitles))
        .transpose()?;
    write_header(&mut octx, container)?;
    Ok(Writer {
        octx,
        venc,
        vos,
        fps,
        audio,
        subs,
        burn,
        frames_out: 0,
    })
}

fn frame_count(tl: &CompositeTimeline, fps: (u32, u32)) -> i64 {
    let (num, den) = (
        tl.duration.0.max(0) as i128 * fps.0 as i128,
        1_000_000_000 * fps.1 as i128,
    );
    let n = (num + den - 1) / den;
    (n as i64).max(1)
}

/// `reaction.mp4`: the camera video (output time = timeline, session pauses removed) and the
/// commentary track. `subs`: an SRT file on the output timeline, muxed as a subtitle track
/// (`mov_text` in MP4, `subrip` in Matroska).
pub fn export_reaction(
    session: &SessionDir,
    tl: &CompositeTimeline,
    subs: Option<&Path>,
    s: &ExportSettings,
    out: &Path,
    cancel: &CancelToken,
) -> Result<ExportReport> {
    rs_media::init();
    with_encoder(&s.encoder, |enc| {
        reaction_with(session, tl, subs, s, enc, out, cancel)
    })
}

fn reaction_with(
    session: &SessionDir,
    tl: &CompositeTimeline,
    subs: Option<&Path>,
    s: &ExportSettings,
    encoder: &str,
    out: &Path,
    cancel: &CancelToken,
) -> Result<ExportReport> {
    let meta = session.meta()?;
    let stage = Staging::new(out)?;
    let commentary = stage.dir.join("commentary.wav");
    let voice = render_commentary(tl, session, &s.mix, &commentary, cancel)?;

    let mut cam = VideoCursor::open(&MediaSource::File(session.camera()))?;
    // camera times are whole ms cut down: smooth them so no frame shows twice (cursor.rs)
    cam.set_cadence(Some((meta.camera.2, meta.camera.3)));
    let (w, h, down) = fit(cam.width, cam.height, s.max_height);
    let fps = sane_fps(Some((meta.camera.2, meta.camera.3)));
    let total = at(tl.duration);
    let mut wr = open_writer(
        &stage.tmp,
        s,
        encoder,
        (w, h),
        fps,
        &[(&commentary, "Commentary", true, voice_language(s))],
        total,
        subs,
    )?;
    let spec = format!("[cam]scale={w}:{h}:flags=bicubic,format=yuv420p[out]");
    let mut comp: Option<Compositor> = None;
    let n = frame_count(tl, fps);
    for k in 0..n {
        cancel.check()?;
        let t = frame_time(k, fps);
        let ct = (output_to_session(tl, t) - meta.camera_start).as_secs_f64();
        let f = cam
            .frame_at(ct)?
            .ok_or_else(|| Error::Media("camera recording has no frames".into()))?;
        if comp.is_none() {
            comp = Some(Compositor::new(&[("cam", f)], fps_tb(fps), &spec)?);
        }
        let c = comp.as_mut().expect("compositor");
        c.push(&mut [f], k)?;
        while let Some(o) = c.pull()? {
            wr.put(o)?;
        }
    }
    if let Some(c) = comp.as_mut() {
        c.finish()?;
        while let Some(o) = c.pull()? {
            wr.put(o)?;
        }
    }
    wr.finish()?;
    stage.commit()?;
    let mut r = report(s, encoder, down.then_some((cam.width, cam.height)));
    r.warnings.extend(voice_warnings(&voice));
    Ok(r)
}

fn fps_tb(fps: (u32, u32)) -> (u32, u32) {
    (fps.1, fps.0)
}

/// What the user should know about the microphone (spec §9): clipping, and echo of the original the
/// canceller could not remove.
pub fn voice_warnings(v: &rs_audio::voice::VoiceReport) -> Vec<String> {
    let mut w = Vec::new();
    if v.clipping.samples > 0 {
        w.push(format!(
            "microphone clipped: {} samples in {} places (lower the input level)",
            v.clipping.samples,
            v.clipping.runs.len()
        ));
    }
    if v.echo.is_some_and(|e| e.needs_headphones()) {
        w.push("echo of the original remained in the microphone (use headphones next time)".into());
    }
    w
}

fn report(s: &ExportSettings, encoder: &str, downscaled_from: Option<(u32, u32)>) -> ExportReport {
    let mut warnings = vec![if encoder == rs_media::hwenc::SOFTWARE {
        format!("video is re-encoded (H.264, CRF {}, preset {})", s.crf, s.preset)
    } else {
        format!("video is re-encoded (H.264, hardware encoder {encoder})")
    }];
    if let Some((w, h)) = downscaled_from {
        warnings.push(format!("video downscaled from {w}x{h}"));
    }
    ExportReport {
        reencoded: true,
        downscaled_from,
        warnings,
        encoder: encoder.to_string(),
    }
}

/// `combined.mp4`: source video following the timeline, camera composited per `s.layout`, and the
/// three audio tracks (the mix first and default, ADR-0009), plus `subs` (SRT, output timeline) as a subtitle track.
pub fn export_combined(
    session: &SessionDir,
    tl: &CompositeTimeline,
    source: &MediaSource,
    subs: Option<&Path>,
    s: &ExportSettings,
    out: &Path,
    cancel: &CancelToken,
) -> Result<ExportReport> {
    export_combined_with_progress(session, tl, source, subs, s, out, cancel, &mut |_| {})
}

/// As [`export_combined`], reporting video progress in 0..1.
#[allow(clippy::too_many_arguments)]
pub fn export_combined_with_progress(
    session: &SessionDir,
    tl: &CompositeTimeline,
    source: &MediaSource,
    subs: Option<&Path>,
    s: &ExportSettings,
    out: &Path,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(f64),
) -> Result<ExportReport> {
    rs_media::init();
    with_encoder(&s.encoder, |enc| {
        combined_with(session, tl, source, subs, s, enc, out, cancel, progress)
    })
}

#[allow(clippy::too_many_arguments)]
fn combined_with(
    session: &SessionDir,
    tl: &CompositeTimeline,
    source: &MediaSource,
    subs: Option<&Path>,
    s: &ExportSettings,
    encoder: &str,
    out: &Path,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(f64),
) -> Result<ExportReport> {
    let meta = session.meta()?;
    let stage = Staging::new(out)?;
    let tracks = render_tracks(tl, session, source, &s.mix, &stage.dir, cancel)?;

    let mut src = VideoCursor::open(source)?;
    let mut cam = VideoCursor::open(&MediaSource::File(session.camera()))?;
    // camera times are whole ms cut down: smooth them so no frame shows twice (cursor.rs)
    cam.set_cadence(Some((meta.camera.2, meta.camera.3)));
    let reaction_only = matches!(s.layout, Layout::ReactionOnly);
    let (base_w, base_h) = if reaction_only {
        (cam.width, cam.height)
    } else {
        (src.width, src.height)
    };
    let (w, h, down) = fit(base_w, base_h, s.max_height);
    let fps = if reaction_only {
        sane_fps(Some((meta.camera.2, meta.camera.3)))
    } else {
        sane_fps(src.fps)
    };

    let g = Geometry {
        out: (w, h),
        src: (src.width, src.height),
        cam: (cam.width, cam.height),
    };
    let (spec, labels) = filter_spec(&s.layout, &g);
    let mut layers = pip_plan(&s.layout, &g)
        .map(|p| layer_frames(&p))
        .unwrap_or_default();

    let total = at(tl.duration);
    // owner, 2026-12-17 (ADR-0009): the mix first and default, so players that ignore the
    // default flag still start with it; then the original, then the commentary alone
    let lang = voice_language(s);
    let track_list = [
        (tracks.mixed.as_path(), "Commentary + Original", true, lang),
        (tracks.original.as_path(), "Original Audio", false, "und"),
        (tracks.commentary.as_path(), "Commentary", false, lang),
    ];
    let mut wr = open_writer(&stage.tmp, s, encoder, (w, h), fps, &track_list, total, subs)?;
    let mut comp: Option<Compositor> = None;
    let n = frame_count(tl, fps);
    let last_src = tl.duration;
    for k in 0..n {
        cancel.check()?;
        progress(k as f64 / n as f64);
        let t = frame_time(k, fps);
        let sp = tl
            .source_position(t)
            .or_else(|| tl.source_position(last_src - Ns(1)))
            .unwrap_or(Ns::ZERO);
        let ct = (output_to_session(tl, t) - meta.camera_start).as_secs_f64();
        let bg = if labels.contains(&"bg") {
            Some(
                src.frame_at(sp.as_secs_f64())?
                    .ok_or_else(|| Error::Media("source has no video frames".into()))?,
            )
        } else {
            None
        };
        let cf = if labels.contains(&"cam") {
            Some(
                cam.frame_at(ct)?
                    .ok_or_else(|| Error::Media("camera recording has no frames".into()))?,
            )
        } else {
            None
        };
        let mut frames: Vec<&mut ff::frame::Video> = bg.into_iter().chain(cf).collect();
        // the style layers come in the order filter_spec lists them (mask, smask, bmask)
        frames.extend(layers.iter_mut().map(|(_, f)| f));
        if frames.len() != labels.len() {
            return Err(Error::Media(format!(
                "{} filter inputs, {} frames",
                labels.len(),
                frames.len()
            )));
        }
        if comp.is_none() {
            let inputs: Vec<(&'static str, &ff::frame::Video)> =
                labels.iter().copied().zip(frames.iter().map(|f| &**f)).collect();
            comp = Some(Compositor::new(&inputs, fps_tb(fps), &spec)?);
        }
        let c = comp.as_mut().expect("compositor");
        c.push(&mut frames, k)?;
        while let Some(o) = c.pull()? {
            wr.put(o)?;
        }
    }
    if let Some(c) = comp.as_mut() {
        c.finish()?;
        while let Some(o) = c.pull()? {
            wr.put(o)?;
        }
    }
    wr.finish()?;
    stage.commit()?;
    progress(1.0);
    let mut r = report(s, encoder, down.then_some((base_w, base_h)));
    r.warnings.extend(voice_warnings(&tracks.voice));
    Ok(r)
}

/// The three audio tracks as separate AAC `.m4a` files in `out_dir`: `original.m4a`,
/// `commentary.m4a` and `commentary_original.m4a` (the ducked mix). Returns their paths.
pub fn export_audio_tracks(
    session: &SessionDir,
    tl: &CompositeTimeline,
    source: &MediaSource,
    mix: &MixSettings,
    out_dir: &Path,
    cancel: &CancelToken,
) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(out_dir)?;
    let outs = [
        (out_dir.join("original.m4a"), "Original Audio"),
        (out_dir.join("commentary.m4a"), "Commentary"),
        (out_dir.join("commentary_original.m4a"), "Commentary + Original"),
    ];
    let stages = outs
        .iter()
        .map(|(p, _)| Staging::new(p))
        .collect::<Result<Vec<_>>>()?;
    let tracks = render_tracks(tl, session, source, mix, &stages[0].dir, cancel)?;
    let pcm = [&tracks.original, &tracks.commentary, &tracks.mixed];
    let total = at(tl.duration);
    for ((stage, (_, title)), pcm) in stages.iter().zip(&outs).zip(pcm) {
        cancel.check()?;
        let mut octx = open_output(&stage.tmp, "mp4")?;
        let mut a = AudioOut::new(&mut octx, pcm, RATE, total, title, true, "und")?;
        write_header(&mut octx, "mp4")?;
        a.finish(&mut octx)?;
        octx.write_trailer().map_err(|e| Error::Media(e.to_string()))?;
    }
    for s in stages {
        s.commit()?;
    }
    Ok(outs.into_iter().map(|(p, _)| p).collect())
}

/// The constant overlay inputs of a styled PiP (see `layout::filter_spec`): `mask` (GRAY8 shape),
/// `smask` (black shadow) and `bmask` (border ring), as YUVA420P with straight alpha.
fn layer_frames(p: &PipPlan) -> Vec<(&'static str, ff::frame::Video)> {
    use ff::format::Pixel;
    fn plane(f: &mut ff::frame::Video, i: usize, w: usize, h: usize, px: impl Fn(usize, usize) -> u8) {
        let stride = f.stride(i);
        let d = f.data_mut(i);
        for y in 0..h {
            for x in 0..w {
                d[y * stride + x] = px(x, y);
            }
        }
    }
    let yuva = |w: u32, h: u32, yuv: [u8; 3], alpha: &[u8]| {
        let mut f = ff::frame::Video::new(Pixel::YUVA420P, w, h);
        let (wu, hu) = (w as usize, h as usize);
        plane(&mut f, 0, wu, hu, |_, _| yuv[0]);
        plane(&mut f, 1, wu.div_ceil(2), hu.div_ceil(2), |_, _| yuv[1]);
        plane(&mut f, 2, wu.div_ceil(2), hu.div_ceil(2), |_, _| yuv[2]);
        plane(&mut f, 3, wu, hu, |x, y| alpha[y * wu + x]);
        f
    };
    let mut out = Vec::new();
    if p.shape != layout::PipShape::Rect {
        let (.., pw, ph) = p.pip;
        let m = layout::pip_mask(pw, ph, p.shape);
        let mut f = ff::frame::Video::new(Pixel::GRAY8, pw, ph);
        plane(&mut f, 0, pw as usize, ph as usize, |x, y| m[y * pw as usize + x]);
        out.push(("mask", f));
    }
    if let (Some((.., sw, sh)), Some(a)) = (p.shadow, layout::shadow_alpha(p)) {
        out.push(("smask", yuva(sw, sh, [16, 128, 128], &a)));
    }
    if let (Some(b), Some(a)) = (p.border, layout::border_alpha(p)) {
        let (.., ow, oh) = b.outer;
        out.push(("bmask", yuva(ow, oh, layout::rgb_to_yuv(b.border.rgb), &a)));
    }
    out
}
