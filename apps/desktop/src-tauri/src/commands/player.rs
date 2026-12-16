//! The source player. Its pictures go to the stage (never through IPC); its user actions go to
//! the recording session while one runs.
use super::project::{ms, project_open};
use crate::state::{ApiError, ApiResult, AppState, Inner, lock};
use rs_core::time::Ns;
use rs_player::{MAX_RATE, MIN_RATE, Player, PlayerOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Largest picture the player decodes for the stage.
const STAGE_SIZE: (u32, u32) = (1920, 1080);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub duration_ms: f64,
    /// Container indices of the audio and text subtitle streams.
    pub audio_tracks: Vec<usize>,
    pub subtitle_tracks: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerStateDto {
    pub playing: bool,
    pub rate: f64,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub ended: bool,
    pub volume: f32,
    pub audio_track: Option<usize>,
    pub subtitle_track: Option<usize>,
    pub subtitle_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PlayerCmd {
    Play,
    Pause,
    Seek {
        to_ms: f64,
    },
    Rate {
        r: f64,
    },
    /// Pause and move `n` frames (negative: back).
    Step {
        n: i32,
    },
    /// 0–2.
    Volume {
        v: f32,
    },
    /// Audio stream (container index), or none for silence.
    Audio {
        idx: Option<usize>,
    },
    /// Text subtitle stream (container index), or none.
    Subtitle {
        idx: Option<usize>,
    },
}

fn state_dto(p: &Player) -> PlayerStateDto {
    let s = p.state();
    PlayerStateDto {
        playing: s.playing,
        rate: s.rate,
        position_ms: ms(s.position),
        duration_ms: ms(s.duration),
        ended: s.ended,
        volume: s.volume,
        audio_track: s.audio_track,
        subtitle_track: s.subtitle_track,
        subtitle_text: p.subtitle_text(),
    }
}

pub(crate) fn state_json(inner: &Inner) -> Option<Value> {
    lock(&inner.player).as_ref().map(|p| json!(state_dto(p)))
}

/// Open the project in `project` and load its source into the player (replacing any player).
pub fn player_open(st: &AppState, project: PathBuf) -> ApiResult<PlayerInfo> {
    if lock(&st.inner.live).is_some() {
        return Err(ApiError::busy("a recording is running"));
    }
    project_open(st, project)?;
    let src = {
        let g = lock(&st.inner.project);
        let o = g
            .as_ref()
            .ok_or_else(|| ApiError::invalid("no project is open"))?;
        o.p.source_media(&o.dir)?
    };
    // close the old player first: two players would fight over the audio device
    lock(&st.inner.player).take();
    let clock = st.inner.clock.clone();
    let out = (st.inner.cfg.audio)(clock.clone())?;
    let player = Player::open(
        &src,
        out,
        clock,
        PlayerOptions {
            video_size: Some(STAGE_SIZE),
            ..PlayerOptions::default()
        },
    )?;
    let live = st.inner.live.clone();
    player.set_listener(Box::new(move |pe| {
        if let Some(l) = lock(&live).as_ref() {
            // a session that cannot journal reports it through its own status
            let _ = l.event(pe.ev);
        }
    }));
    player.sync();
    let info = PlayerInfo {
        duration_ms: ms(player.state().duration),
        audio_tracks: player.audio_tracks(),
        subtitle_tracks: player.subtitle_tracks(),
    };
    *lock(&st.inner.player) = Some(player);
    Ok(info)
}

pub fn player_cmd(st: &AppState, cmd: PlayerCmd) -> ApiResult<PlayerStateDto> {
    let g = lock(&st.inner.player);
    let p = g.as_ref().ok_or_else(|| ApiError::invalid("no video is open"))?;
    match cmd {
        PlayerCmd::Play => p.play(),
        PlayerCmd::Pause => p.pause(),
        PlayerCmd::Seek { to_ms } => {
            if !(to_ms.is_finite() && to_ms >= 0.0) {
                return Err(ApiError::invalid(format!("cannot seek to {to_ms} ms")));
            }
            p.seek(Ns::from_secs_f64(to_ms / 1000.0))
        }
        PlayerCmd::Rate { r } => {
            if !(MIN_RATE..=MAX_RATE).contains(&r) {
                return Err(ApiError::invalid(format!(
                    "speed {r} is outside {MIN_RATE}–{MAX_RATE}"
                )));
            }
            p.set_rate(r)
        }
        PlayerCmd::Step { n } => {
            if n == 0 || n.abs() > 1000 {
                return Err(ApiError::invalid(format!("cannot step {n} frames")));
            }
            p.step(n)
        }
        PlayerCmd::Volume { v } => {
            if !(0.0..=2.0).contains(&v) {
                return Err(ApiError::invalid(format!("volume {v} is outside 0–2")));
            }
            p.set_volume(v)
        }
        PlayerCmd::Audio { idx } => {
            if let Some(i) = idx
                && !p.audio_tracks().contains(&i)
            {
                return Err(ApiError::invalid(format!("no audio track {i}")));
            }
            p.select_audio(idx)
        }
        PlayerCmd::Subtitle { idx } => {
            if let Some(i) = idx
                && !p.subtitle_tracks().contains(&i)
            {
                return Err(ApiError::invalid(format!("no subtitle track {i}")));
            }
            p.select_subtitle(idx)
        }
    }
    p.sync();
    Ok(state_dto(p))
}

pub fn player_state(st: &AppState) -> ApiResult<PlayerStateDto> {
    let g = lock(&st.inner.player);
    let p = g.as_ref().ok_or_else(|| ApiError::invalid("no video is open"))?;
    Ok(state_dto(p))
}
