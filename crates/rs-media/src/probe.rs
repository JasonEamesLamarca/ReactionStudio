//! Stream-level inspection of a media source.
use crate::{MediaSource, fferr};
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    Data,
    Other,
}

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub index: usize,
    pub kind: StreamKind,
    pub codec: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<(u32, u32)>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    /// Video: clockwise rotation needed for display (0/90/180/270). 0 for other streams.
    pub rotation: u16,
    /// Video: pixel aspect ratio. (1, 1) for other streams.
    pub sar: (u32, u32),
}

#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub container: String,
    pub duration: Option<Ns>,
    pub streams: Vec<StreamInfo>,
}

/// Inspect `src`. Unreadable, truncated or non-media input returns `Error::Media`, never panics.
pub fn probe(src: &MediaSource) -> Result<MediaInfo> {
    let ictx = src.open()?;
    let mut streams = Vec::new();
    for st in ictx.streams() {
        let params = st.parameters();
        let kind = match params.medium() {
            ff::media::Type::Video => StreamKind::Video,
            ff::media::Type::Audio => StreamKind::Audio,
            ff::media::Type::Subtitle => StreamKind::Subtitle,
            ff::media::Type::Data => StreamKind::Data,
            _ => StreamKind::Other,
        };
        let meta = st.metadata();
        let mut info = StreamInfo {
            index: st.index(),
            kind,
            codec: params.id().name().to_owned(),
            width: None,
            height: None,
            fps: None,
            sample_rate: None,
            channels: None,
            language: meta.get("language").map(str::to_owned),
            // MP4 keeps a track title in the udta `name` atom
            title: meta.get("title").or_else(|| meta.get("name")).map(str::to_owned),
            default: st
                .disposition()
                .contains(ff::format::stream::Disposition::DEFAULT),
            rotation: 0,
            sar: (1, 1),
        };
        let ctx = ff::codec::context::Context::from_parameters(params).map_err(fferr)?;
        match kind {
            StreamKind::Video => {
                let d = ctx.decoder().video().map_err(fferr)?;
                let tf = crate::display::DisplayTransform::from_stream(&st);
                info.rotation = tf.rotation;
                info.sar = tf.sar;
                info.width = Some(d.width());
                info.height = Some(d.height());
                let r = st.avg_frame_rate();
                if r.numerator() > 0 && r.denominator() > 0 {
                    info.fps = Some((r.numerator() as u32, r.denominator() as u32));
                }
            }
            StreamKind::Audio => {
                let d = ctx.decoder().audio().map_err(fferr)?;
                info.sample_rate = Some(d.rate());
                info.channels = Some(d.channel_layout().channels() as u16);
            }
            _ => {}
        }
        streams.push(info);
    }
    if streams.is_empty() {
        return Err(Error::Media("no streams".into()));
    }
    let d = ictx.duration();
    let duration = (d > 0).then(|| Ns(d * 1000)); // AV_TIME_BASE is microseconds
    Ok(MediaInfo {
        container: ictx.format().name().to_owned(),
        duration,
        streams,
    })
}
