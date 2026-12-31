//! Subtitle style and its ASS `[V4+ Styles]` header.
use serde::{Deserialize, Serialize};

/// Vertical position (ASS numpad alignment 2, 5, 8: centred horizontally).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Bottom,
    Middle,
    Top,
}

impl Align {
    fn numpad(self) -> u8 {
        match self {
            Align::Bottom => 2,
            Align::Middle => 5,
            Align::Top => 8,
        }
    }
}

/// How subtitles look. The default reproduces the Plan 3 header byte for byte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    pub font: String,
    /// Font size in ASS script pixels (the script is 384×288).
    pub size: u32,
    pub rgb: [u8; 3],
    /// An opaque box behind the text instead of an outline.
    pub background: Option<[u8; 3]>,
    /// 0..=1, applied to the text and the box.
    pub opacity: f32,
    pub align: Align,
    pub outline: u32,
    pub margin_v: u32,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        SubtitleStyle {
            font: "Arial".into(),
            size: 16,
            rgb: [255, 255, 255],
            background: None,
            opacity: 1.0,
            align: Align::Bottom,
            outline: 1,
            margin_v: 10,
        }
    }
}

impl SubtitleStyle {
    /// Values a renderer can use: size 1..=200, opacity 0..=1, outline and margin capped, and a
    /// font name without the characters that delimit ASS fields.
    pub fn sanitized(&self) -> SubtitleStyle {
        let font: String = self
            .font
            .chars()
            .filter(|c| !matches!(c, ',' | '\n' | '\r' | '{' | '}'))
            .take(64)
            .collect();
        SubtitleStyle {
            font: if font.trim().is_empty() {
                "Arial".into()
            } else {
                font.trim().to_string()
            },
            size: self.size.clamp(1, 200),
            rgb: self.rgb,
            background: self.background,
            opacity: if self.opacity.is_finite() {
                self.opacity.clamp(0.0, 1.0)
            } else {
                1.0
            },
            align: self.align,
            outline: self.outline.min(20),
            margin_v: self.margin_v.min(288),
        }
    }
}

impl SubtitleStyle {
    /// The same style for subtitles painted into the picture (`rs_export::burn`).
    pub fn burn(&self) -> rs_export::burn::BurnStyle {
        use rs_export::burn::BurnAlign;
        let s = self.sanitized();
        rs_export::burn::BurnStyle {
            font: s.font,
            size: s.size,
            rgb: s.rgb,
            background: s.background,
            opacity: s.opacity,
            align: match s.align {
                Align::Bottom => BurnAlign::Bottom,
                Align::Middle => BurnAlign::Middle,
                Align::Top => BurnAlign::Top,
            },
            outline: s.outline,
            margin_v: s.margin_v,
        }
    }
}

/// `&HAABBGGRR` with ASS alpha (0 = opaque), lower-case hex without padding (as Plan 3 wrote it).
fn colour(rgb: [u8; 3], opacity: f32) -> String {
    let a = ((1.0 - opacity) * 255.0).round() as u32;
    let v = (a << 24) | ((rgb[2] as u32) << 16) | ((rgb[1] as u32) << 8) | rgb[0] as u32;
    format!("&H{v:x}")
}

/// The ASS script header (`[Script Info]`, one `Default` style, the `[Events]` format line).
pub fn ass_header(style: &SubtitleStyle) -> String {
    let s = style.sanitized();
    let primary = colour(s.rgb, s.opacity);
    let (back, border_style) = match s.background {
        Some(b) => (colour(b, s.opacity), 3),
        None => ("&H0".to_string(), 1),
    };
    format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 384\nPlayResY: 288\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Default,{},{},{primary},{primary},&H0,{back},0,0,0,0,100,100,0,0,{border_style},{},0,{},10,10,{},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        s.font,
        s.size,
        s.outline,
        s.align.numpad(),
        s.margin_v
    )
}
