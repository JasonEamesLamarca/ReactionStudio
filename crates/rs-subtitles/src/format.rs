//! SRT and WebVTT serialisation.
use crate::Cue;
use rs_core::time::Ns;

fn stamp(t: Ns, sep: char) -> String {
    let ms = t.0.max(0) / 1_000_000;
    let (h, m, s, f) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    format!("{h:02}:{m:02}:{s:02}{sep}{f:03}")
}

/// Non-empty lines only: a blank line would end the cue in both formats.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty())
}

pub fn to_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n",
            i + 1,
            stamp(c.start, ','),
            stamp(c.end, ',')
        ));
        for l in lines(&c.text) {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

fn vtt_escape(l: &str) -> String {
    l.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn to_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for c in cues {
        out.push_str(&format!("{} --> {}\n", stamp(c.start, '.'), stamp(c.end, '.')));
        for l in lines(&c.text) {
            out.push_str(&vtt_escape(l));
            out.push('\n');
        }
        out.push('\n');
    }
    out
}
