//! Text subtitles from the source file: all cues of one stream, loaded once (text is small).
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use rs_media::MediaSource;

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Plain text of an ASS event line as libavcodec produces it
/// (`ReadOrder,Layer,Style,Name,MarginL,MarginR,MarginV,Effect,Text`): override blocks removed,
/// `\N` line breaks kept as newlines.
pub fn ass_to_text(line: &str) -> String {
    let text = line.splitn(9, ',').nth(8).unwrap_or(line);
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.replace("\\N", "\n").replace("\\n", "\n").trim().to_string()
}

/// Read every cue of subtitle stream `stream` (container index). Bitmap subtitles give no cues.
pub fn load(src: &MediaSource, stream: usize) -> Result<Vec<Cue>> {
    let mut ictx = src.open()?;
    let st = ictx
        .stream(stream)
        .filter(|s| s.parameters().medium() == ff::media::Type::Subtitle)
        .ok_or_else(|| Error::InvalidInput(format!("stream {stream} is not a subtitle stream")))?;
    let tb = f64::from(st.time_base());
    let start = rs_media::start_offset(&ictx);
    let mut dec = ff::codec::context::Context::from_parameters(st.parameters())
        .map_err(|e| Error::Media(e.to_string()))?
        .decoder()
        .subtitle()
        .map_err(|e| Error::Media(e.to_string()))?;
    let mut cues = Vec::new();
    for (s, pkt) in ictx.packets() {
        if s.index() != stream {
            continue;
        }
        let mut sub = ff::Subtitle::new();
        if !dec.decode(&pkt, &mut sub).unwrap_or(false) {
            continue;
        }
        let Some(pts) = pkt.pts() else { continue };
        let t0 = pts as f64 * tb - start;
        let begin = t0 + sub.start() as f64 / 1000.0;
        let end = if sub.end() > sub.start() && sub.end() != u32::MAX {
            t0 + sub.end() as f64 / 1000.0
        } else {
            t0 + pkt.duration() as f64 * tb
        };
        let mut text = Vec::new();
        for r in sub.rects() {
            match r {
                ff::subtitle::Rect::Text(t) => text.push(t.get().trim().to_string()),
                ff::subtitle::Rect::Ass(a) => text.push(ass_to_text(a.get())),
                _ => {}
            }
        }
        let text = text.join("\n");
        if !text.is_empty() && end > begin {
            cues.push(Cue {
                start: begin,
                end,
                text,
            });
        }
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    Ok(cues)
}

/// Text on screen at `t` (overlapping cues are joined).
pub fn text_at(cues: &[Cue], t: f64) -> Option<String> {
    let on: Vec<&str> = cues
        .iter()
        .filter(|c| c.start <= t && t < c.end)
        .map(|c| c.text.as_str())
        .collect();
    (!on.is_empty()).then(|| on.join("\n"))
}
