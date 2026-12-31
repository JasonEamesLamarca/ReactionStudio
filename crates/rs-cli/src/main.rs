//! `reactionstudio` command-line interface (spec §17).
//!
//! `--json`: results as JSON on stdout, errors as `{"error":{"code","message"}}` on stderr.
//! Exit codes: 0 ok, 2 usage, 3 invalid input, 4 processing error, 5 cancelled.
mod cmd;

use clap::{Parser, Subcommand, ValueEnum};
use rs_core::{CancelToken, Error};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "reactionstudio",
    version,
    about = "Record reactions to a video and export them"
)]
struct Cli {
    /// Machine-readable output: JSON on stdout, JSON errors on stderr.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Inspect a media file or URL.
    Media {
        #[command(subcommand)]
        cmd: MediaCmd,
    },
    /// Create, validate or list projects.
    Project {
        #[command(subcommand)]
        cmd: ProjectCmd,
    },
    /// Record sessions.
    Session {
        #[command(subcommand)]
        cmd: SessionCmd,
    },
    /// Transcribe a session's commentary locally (Whisper).
    Transcribe {
        project: PathBuf,
        /// Session id (default: the latest session).
        #[arg(long)]
        session: Option<String>,
        /// Model name from the catalogue (tiny, base, small, with .en variants), or `auto`: the
        /// best installed model for this computer (see `models recommend`).
        #[arg(long, default_value = "base")]
        model: String,
        /// Models folder (default: the user cache folder, see `diagnostics`).
        #[arg(long)]
        models_dir: Option<PathBuf>,
        /// `auto` or an ISO 639-1 code.
        #[arg(long, default_value = "auto")]
        language: String,
        /// Allow downloading the model if it is not installed.
        #[arg(long)]
        download_model: bool,
    },
    /// Whisper models: what is installed, which one suits this computer, install and remove.
    Models {
        /// Models folder (default: the user cache folder, see `diagnostics`).
        #[arg(long, global = true)]
        models_dir: Option<PathBuf>,
        #[command(subcommand)]
        cmd: ModelsCmd,
    },
    /// Subtitle files from a transcript.
    Subtitles {
        #[command(subcommand)]
        cmd: SubtitlesCmd,
    },
    /// Audio tracks.
    Audio {
        #[command(subcommand)]
        cmd: AudioCmd,
    },
    /// Render `exports/reaction.mp4` and `exports/combined.mp4`.
    Render {
        project: PathBuf,
        #[arg(long)]
        session: Option<String>,
        #[arg(long, value_enum)]
        layout: Option<LayoutArg>,
        /// Picture-in-picture corner.
        #[arg(long, value_enum)]
        corner: Option<CornerArg>,
        /// Picture-in-picture width as a fraction of the output width (0.05..=1).
        #[arg(long)]
        size: Option<f32>,
        /// x264 preset (ultrafast … veryslow).
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        crf: Option<u8>,
        /// Do not add a subtitle track even if a transcript exists.
        #[arg(long)]
        no_subtitles: bool,
        /// Paint the subtitles into the picture (`on`) instead of adding a subtitle track
        /// (`off`); saved in the project like the other options.
        #[arg(long, value_name = "on|off")]
        burn_subtitles: Option<String>,
        /// Video encoder: `auto` (first working hardware encoder, else libx264), `software`, or an
        /// FFmpeg encoder name from `diagnostics` (`hw_encoders`).
        #[arg(long)]
        encoder: Option<String>,
    },
    /// Copy one project asset to a file.
    Export {
        project: PathBuf,
        #[arg(long)]
        session: Option<String>,
        #[arg(long, value_enum)]
        asset: Asset,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },
    /// FFmpeg build, encoders, CPU, memory and disk.
    Diagnostics,
    /// Cameras and microphones.
    Devices {
        #[command(subcommand)]
        cmd: DevicesCmd,
    },
    /// Measure rendering speed and memory on this machine.
    Benchmark {
        #[command(subcommand)]
        cmd: BenchmarkCmd,
    },
}

#[derive(Subcommand)]
pub enum ModelsCmd {
    /// The catalogue: size, whether each model is installed, and its measured speed if known.
    List,
    /// Measure the installed models on this computer and name the model to use: the most accurate
    /// one that transcribes at least `--min-speed` times faster than real time and fits in memory.
    Recommend {
        /// Seconds of speech per second of work that the model must reach.
        #[arg(long, default_value_t = rs_transcribe::bench::DEFAULT_TARGET_SPEED)]
        min_speed: f64,
        /// Choose among the English-only (`.en`) models.
        #[arg(long)]
        english: bool,
        /// Measure again instead of using saved measurements.
        #[arg(long)]
        refresh: bool,
    },
    /// Download and verify models, or take them from local files with `--from`.
    Install {
        /// Model names from the catalogue.
        #[arg(required_unless_present = "recommended", conflicts_with = "recommended")]
        names: Vec<String>,
        /// Install the model that suits this computer (measures as it goes; with nothing
        /// installed, the smallest model is installed first).
        #[arg(long)]
        recommended: bool,
        /// A model file, or a folder that holds `ggml-<name>.bin` files; nothing is downloaded.
        #[arg(long)]
        from: Option<PathBuf>,
        /// With `--recommended`: the speed the model must reach.
        #[arg(long, default_value_t = rs_transcribe::bench::DEFAULT_TARGET_SPEED, requires = "recommended")]
        min_speed: f64,
        /// With `--recommended`: choose among the English-only (`.en`) models.
        #[arg(long, requires = "recommended")]
        english: bool,
    },
    /// Delete installed models.
    Remove {
        #[arg(required = true)]
        names: Vec<String>,
    },
}

#[derive(Subcommand)]
enum DevicesCmd {
    /// List cameras (V4L2) and microphones.
    List,
}

#[derive(Subcommand)]
enum BenchmarkCmd {
    /// Render a generated 1080p30 source with a simulated session; reports the real-time factor
    /// and peak memory of `render`.
    Render {
        /// Source length in minutes.
        #[arg(long, default_value_t = 2.0)]
        minutes: f64,
    },
}

#[derive(Subcommand)]
enum MediaCmd {
    Inspect {
        src: String,
        #[arg(long)]
        allow_remote: bool,
    },
}

#[derive(Subcommand)]
enum ProjectCmd {
    Create {
        dir: PathBuf,
        #[arg(long)]
        source: String,
        #[arg(long)]
        name: String,
    },
    Validate {
        dir: PathBuf,
    },
    /// Projects in the index, most recent first.
    List,
    /// Copy a project into a new folder: new id, sessions, transcripts and subtitles; no exports;
    /// the original video is referenced, not copied.
    Duplicate {
        src: PathBuf,
        dst: PathBuf,
        #[arg(long)]
        name: String,
    },
    /// Write the project to a zip archive (project files at its root).
    Archive {
        dir: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Store the original video in the archive (`media/<file name>`).
        #[arg(long)]
        include_source: bool,
        /// Include `exports/`.
        #[arg(long)]
        include_exports: bool,
    },
    /// Unpack a project archive into a new (or empty) folder.
    Restore {
        zip: PathBuf,
        dst: PathBuf,
    },
}

#[derive(Subcommand)]
enum SessionCmd {
    Record {
        project: PathBuf,
        /// Simulated devices driven by a script file.
        #[arg(long, conflicts_with = "live", required_unless_present = "live")]
        simulate: Option<PathBuf>,
        /// Record from real devices while the source plays (headless player). Ctrl-C stops.
        #[arg(long, requires = "duration")]
        live: bool,
        /// Live: seconds to record.
        #[arg(long, requires = "live")]
        duration: Option<f64>,
        /// Live: camera id from `devices list`, or `test` for a test pattern (default: first camera).
        #[arg(long, requires = "live")]
        camera: Option<String>,
        /// Live: microphone id or name from `devices list`, or `default`.
        #[arg(long, requires = "live")]
        mic: Option<String>,
        /// Live: player actions on the session clock (the `script` object of `--simulate`).
        #[arg(long, requires = "live")]
        script: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum SubtitlesCmd {
    /// Print the session's subtitles (the edited cues, or cues generated from the transcript).
    Show {
        project: PathBuf,
        #[arg(long)]
        session: Option<String>,
    },
    /// Replace the session's subtitles with a cue document (JSON, as `show --json` prints it).
    Set {
        project: PathBuf,
        file: PathBuf,
        #[arg(long)]
        session: Option<String>,
    },
    Export {
        project: PathBuf,
        #[arg(long)]
        session: Option<String>,
        #[arg(long, value_enum, default_value = "srt")]
        format: SubFormat,
        #[arg(long, value_enum, default_value = "combined")]
        timeline: TimelineArg,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },
}

#[derive(Subcommand)]
enum AudioCmd {
    /// Write the three tracks as `.m4a` files.
    Mix {
        project: PathBuf,
        #[arg(long)]
        session: Option<String>,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum LayoutArg {
    Pip,
    SideBySide,
    Split,
    ReactionOnly,
    OriginalOnly,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum CornerArg {
    Tl,
    Tr,
    Bl,
    Br,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SubFormat {
    Srt,
    Vtt,
    Ass,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum TimelineArg {
    /// Session clock (pauses included).
    Session,
    Reaction,
    Combined,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Asset {
    Mic,
    Camera,
    Transcript,
    Srt,
    Vtt,
    Ass,
    Timeline,
}

/// A command's result: JSON for `--json`, text otherwise, and the exit code.
pub struct Out {
    pub json: Value,
    pub text: String,
    pub code: i32,
}

impl Out {
    pub fn ok(json: Value, text: impl Into<String>) -> Out {
        Out {
            json,
            text: text.into(),
            code: 0,
        }
    }
}

/// Context every command gets.
pub struct Ctx {
    pub json: bool,
    pub cancel: CancelToken,
}

impl Ctx {
    /// Human progress on stderr (silent with `--json`).
    pub fn note(&self, msg: &str) {
        if !self.json {
            eprintln!("{msg}");
        }
    }
}

fn error_code(e: &Error) -> (&'static str, i32) {
    match e {
        Error::InvalidInput(_) => ("invalid_input", 3),
        Error::Unsupported(_) => ("unsupported", 3),
        Error::Io(_) => ("io", 4),
        Error::Media(_) => ("processing", 4),
        Error::Cancelled => ("cancelled", 5),
    }
}

fn fail(json: bool, code: &str, message: &str, exit: i32) -> ! {
    if json {
        eprintln!("{}", json!({"error": {"code": code, "message": message}}));
    } else {
        eprintln!("error: {message}");
    }
    std::process::exit(exit)
}

fn main() {
    let json_flag = std::env::args().any(|a| a == "--json");
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            use clap::error::ErrorKind;
            if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) || !json_flag {
                e.exit();
            }
            let msg = e.render().to_string();
            let first = msg
                .lines()
                .next()
                .unwrap_or("usage error")
                .trim_start_matches("error: ");
            fail(true, "usage", first, 2);
        }
    };
    let ctx = Ctx {
        json: cli.json,
        cancel: CancelToken::new(),
    };
    let c = ctx.cancel.clone();
    if let Err(e) = ctrlc::set_handler(move || c.cancel()) {
        fail(
            cli.json,
            "io",
            &format!("cannot install the interrupt handler: {e}"),
            4,
        );
    }
    rs_media::init();
    match rs_media::check_ffmpeg_abi() {
        Ok(()) => {}
        // a build without recorded header versions still runs; diagnostics reports it
        Err(rs_core::Error::Unsupported(_)) => {}
        Err(e) => fail(cli.json, "processing", &e.to_string(), 4),
    }
    match cmd::run(cli.cmd, &ctx) {
        Ok(out) => {
            if cli.json {
                println!("{}", out.json);
            } else if !out.text.is_empty() {
                println!("{}", out.text);
            }
            std::process::exit(out.code)
        }
        Err(e) => {
            let (code, exit) = error_code(&e);
            let msg = match &e {
                Error::InvalidInput(m) | Error::Media(m) | Error::Unsupported(m) => m.clone(),
                other => other.to_string(),
            };
            fail(cli.json, code, &msg, exit)
        }
    }
}
