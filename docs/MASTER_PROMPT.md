# MASTER DEVELOPMENT PROMPT — ReactionStudio
## 1. Mission and objectives
Act as a principal software architect, senior Rust developer, multimedia engineer, audio processing specialist, AI engineer, UI/UX designer, cybersecurity engineer, DevOps engineer and open-source project maintainer.
Design, implement, test, document and publish a complete, production-quality, open-source application called ReactionStudio.
ReactionStudio is a high-performance, cross-platform application that allows users to watch videos while simultaneously recording their reactions and spoken commentary using a camera and microphone connected to the same device.
The application must generate two independent video outputs:
A standalone video containing the user's reactions and commentary.
A composite video containing the original video with the user's reaction video embedded as a configurable Picture-in-Picture (PiP) overlay.
The composite video must contain three independently selectable audio tracks and automatically generated subtitles based on the user's spoken commentary.
The application must be local-first, privacy-focused, resource-efficient and capable of operating entirely offline once its dependencies and transcription models are installed.
Do not merely produce a prototype, architecture proposal or demonstration. Implement a functional, maintainable application suitable for public distribution.
## 2. Target platforms
Support the following operating systems:
Microsoft Windows — x86-64 and ARM64.
Linux — x86-64 and ARM64.
Apple macOS — Intel and Apple Silicon.
Apple iOS — iPhone and, where practical, iPad.
Android — primarily ARM64.
Use a shared codebase wherever technically possible.
Platform-specific components are permitted for hardware access, multimedia acceleration, filesystem integration, permissions, native UI surfaces and operating system APIs.
Do not sacrifice performance, recording reliability or output quality merely to achieve complete code sharing.
The application must not require Docker, WSL, a remote server or an external backend to operate.
## 3. Technology and architecture
Use Rust as the primary language for the application core.
Use the following technologies as the preferred starting architecture:
Rust for core application logic and multimedia orchestration.
Tauri 2 for the cross-platform application shell.
TypeScript and a lightweight frontend framework for the UI.
FFmpeg libraries for multimedia decoding, encoding, filtering and muxing.
Native multimedia APIs where they provide superior performance or compatibility.
whisper.cpp for local AI-powered speech recognition.
SQLite for project metadata, application settings and recording session management.
Platform-native secure storage for any sensitive settings.
Evaluate the proposed technologies against current stable versions and actual platform capabilities before committing to them.
Document architecture decisions using Architecture Decision Records (ADRs).
If Tauri cannot reliably support low-latency video rendering, simultaneous camera capture or hardware acceleration on a particular platform, implement native rendering surfaces or platform-specific adapters.
Do not route raw video frames through JavaScript or JSON-based IPC interfaces.
Use typed Rust interfaces, native memory buffers, zero-copy transfers and GPU-backed surfaces wherever practical.
Use Swift and Kotlin for platform-native integrations where necessary.
Avoid Electron, mandatory Python runtimes and unnecessarily heavy runtime dependencies.
## 4. Core architecture modules
Organize the application as a modular Rust workspace with clearly defined interfaces.
Required modules:
Application core.
Media source management.
Video playback engine.
Camera capture engine.
Microphone capture engine.
Audio processing engine.
Audio/video synchronization engine.
Picture-in-Picture compositor.
GPU acceleration layer.
Speech transcription engine.
Subtitle management engine.
Video export engine.
Project and session management.
Background job management.
Platform abstraction layer.
Desktop and mobile UI.
Command-line interface.
Diagnostics and performance monitoring.
Keep modules independently testable and loosely coupled.
The multimedia processing engine must remain usable independently of the graphical interface.
## 5. Video input and playback
Allow users to import videos from:
Local filesystem.
External storage devices.
Network-mounted storage.
Mobile media libraries.
Native file selection interfaces.
Supported direct HTTP/HTTPS media URLs.
Supported non-DRM streaming sources.
For remote media, implement appropriate buffering and seeking capabilities.
Do not implement DRM circumvention or mechanisms intended to bypass access controls.
Support common input formats, subject to available decoders:
MP4.
MKV.
MOV.
WebM.
AVI.
MPEG-TS.
M4V.
Support common codecs, including H.264, H.265/HEVC, AV1, VP8 and VP9 where available.
The playback interface must include:
Play and pause.
Timeline navigation.
Seeking.
Full-screen mode.
Volume control.
Audio track selection.
Subtitle selection.
Playback speed control.
Frame-by-frame navigation where supported.
Video metadata inspection.
Support input resolutions up to 4K initially, with an extensible architecture for higher resolutions.
Never upscale video by default.
## 6. Reaction recording
Allow simultaneous playback of the original video and recording from the user's camera and microphone.
Support:
Integrated webcams.
External USB webcams.
Front-facing mobile cameras.
Rear-facing mobile cameras.
Integrated microphones.
External USB microphones.
Bluetooth microphones where supported.
Professional audio interfaces where supported.
Allow independent camera and microphone selection.
Provide a live camera preview before recording begins.
Allow users to configure:
Camera resolution.
Frame rate.
Exposure and focus where supported.
Camera orientation.
Horizontal mirroring.
Microphone gain.
Audio input device.
Noise reduction.
Echo cancellation.
Support camera recording resolutions including 480p, 720p, 1080p and 4K, depending on hardware capability.
Support 24, 25, 30, 50 and 60 FPS where available.
Do not upscale camera recordings.
Provide recording controls including start, pause, resume, stop, cancel and restart.
Display recording duration, audio levels, available storage, dropped frames and camera status.
Always clearly indicate when the camera or microphone is recording.
## 7. Recording synchronization
Implement robust synchronization between:
Original video timeline.
Original audio timeline.
Camera video.
Microphone audio.
Session recording timeline.
Use monotonic clocks, presentation timestamps and explicit timeline mappings.
Implement audio clock drift correction and timestamp reconciliation.
The application must support users pausing the original video to provide extended commentary.
When the original video is paused:
Continue recording the camera and microphone unless the entire recording session is explicitly paused.
Preserve the original video frame in the composite timeline.
Suppress original audio while playback is paused.
Continue displaying and recording commentary.
Maintain correct synchronization when playback resumes.
Record playback events such as play, pause, seek and playback speed changes.
Support backward and forward seeking during reaction sessions without corrupting the output timeline.
The composite output must faithfully reconstruct what the user watched and when they commented, including pauses, repeated scenes and playback-speed changes.
Maintain a session event journal that allows deterministic reconstruction of the final composite.
Never rely exclusively on matching elapsed recording durations.
## 8. Picture-in-Picture compositor
Generate a composite video consisting of the original video and the camera recording.
Provide configurable reaction overlay settings:
Top-left.
Top-right.
Bottom-left.
Bottom-right.
Custom drag-and-drop positioning.
Adjustable overlay size.
Adjustable opacity.
Rectangular or circular presentation.
Rounded corners.
Configurable borders.
Configurable margins.
Optional drop shadow.
Aspect-ratio preservation.
Camera cropping and zoom.
Provide additional layouts:
Side-by-side.
Split screen.
Reaction-only.
Original-only.
Custom layout presets.
Allow users to reposition or resize the reaction overlay after recording without having to record the session again.
Keep the original video and camera recording as independent sources until final rendering.
Use GPU-accelerated compositing where available.
Avoid unnecessary re-encoding and frame copies.
## 9. Audio processing and mixing
Audio quality is a critical project requirement.
The application must independently capture or obtain:
A. The original video's selected digital audio track.
B. The microphone recording containing the user's spoken commentary.
Obtain the original audio directly from the media playback or decoding pipeline.
Do not capture the original audio indirectly through the microphone.
Implement the following processing capabilities:
Automatic gain control.
Microphone noise suppression.
Acoustic echo cancellation.
High-pass filtering.
Optional equalization.
Dynamic range compression.
Voice activity detection.
Audio normalization.
Peak limiting.
Automatic audio ducking.
Manual gain adjustment.
Clipping detection.
Use the actual playback signal as a reference for acoustic echo cancellation where technically supported.
Recommend headphones when acoustic echo cancellation cannot reliably eliminate speaker feedback.
Preserve a clean microphone recording independently of the processed audio.
The mixed audio track must prioritize spoken commentary while retaining the original video's sound in the background.
Implement intelligent sidechain compression or equivalent audio ducking.
When commentary is detected:
Reduce original audio volume.
Preserve commentary clarity.
Apply configurable attack and release times.
Avoid abrupt volume transitions.
When commentary stops, gradually restore the original video volume.
Use configurable initial ducking attenuation of approximately 12–18 dB.
Provide configurable loudness targets, including a default stereo export target of approximately -16 LUFS and a true-peak ceiling of -1 dBTP.
Treat these values as adjustable presets rather than hardcoded requirements.
Provide an interactive audio mixer with live preview and separate original, commentary and mixed audio level controls.
## 10. Mandatory multi-track audio output
The composite video must contain three independent, selectable audio streams.
### Audio track 1 — Original audio
Original video's selected audio.
No commentary.
No ducking.
No unnecessary normalization or audio effects.
Preserve original audio quality wherever possible.
Reflect playback pauses, seeks and speed changes in the session timeline.
### Audio track 2 — Commentary
User's microphone audio.
No intentional original video audio.
Optional speech enhancement.
Optional noise suppression.
Optional normalization.
### Audio track 3 — Commentary + Original
Commentary as the primary audio.
Original video audio in the background.
Intelligent automatic ducking.
Balanced loudness.
Peak protection.
Mark audio track 3 as the default playback track.
Set descriptive metadata for each stream:
Original Audio.
Commentary.
Commentary + Original.
Assign appropriate language metadata where known.
The three streams must be independently selectable in compatible multimedia players and editing applications.
Do not substitute stereo channels for independent audio tracks.
Use FFprobe or equivalent automated inspection to verify that exported files contain exactly three audio streams, with the correct metadata and default-track disposition.
Document that some mobile or browser-based media players may not expose audio track selection despite the tracks being present.
## 11. Speech transcription
Integrate fully local AI-powered speech transcription using whisper.cpp or another demonstrably superior open-source alternative.
Transcribe the microphone commentary, not the original video's audio.
Support:
Automatic language detection.
Manual language selection.
Multilingual transcription.
Timestamped transcription.
Word-level timestamps where supported.
Segment-level timestamps.
Voice activity detection.
Optional speaker diarization if a suitable local model is available.
Configurable transcription models.
Provide model selection based on available hardware, memory and desired accuracy.
Support small, quantized models for mobile devices and larger models for powerful desktop systems.
Allow model downloads on demand.
Validate downloaded models using checksums and verify redistribution licences.
Once models are installed, transcription must operate without an internet connection.
Support two transcription modes:
Post-recording transcription as the default reliable mode.
Optional real-time transcription where hardware performance permits.
Do not allow transcription workloads to degrade recording reliability.
If resources become constrained, automatically prioritize camera and microphone capture over live transcription.
Provide progress indicators and cancellation controls.
## 12. Subtitle generation and editing
Automatically convert commentary transcription into synchronized subtitles.
Generate the following formats:
SRT.
WebVTT.
ASS as an optional advanced format.
Embedded MP4-compatible text subtitles.
Embedded MKV-compatible subtitle streams.
Provide subtitle editing capabilities:
Edit transcription text.
Adjust timestamps.
Split and merge segments.
Delete incorrect subtitles.
Search and replace.
Correct language identification.
Preview subtitle appearance.
Regenerate selected sections.
Provide configurable subtitle styling:
Font.
Font size.
Font colour.
Background colour.
Opacity.
Alignment.
Outline.
Screen position.
Support both:
Soft subtitles that can be enabled or disabled.
Optional hardcoded subtitles rendered into the video.
Soft subtitles must be the default.
Generate separate subtitle timeline mappings for reaction-only and composite exports when their timelines differ.
Do not hallucinate subtitles during silence. Use voice activity detection and transcription confidence information to reduce erroneous output.
## 13. Output files
Every completed recording session must generate at least two video deliverables.
### Output A — Standalone reaction video
Filename: reaction.mp4
Contains:
Camera video.
User commentary audio.
Embedded commentary subtitles where supported.
Appropriate metadata.
This output must remain independent of the original source video.
### Output B — Composite reaction video
Filename: combined.mp4
Contains:
Original video.
Configurable Picture-in-Picture reaction video.
Original audio track.
Commentary audio track.
Mixed commentary and original audio track.
Embedded commentary subtitles.
The mixed track must be selected by default.
### Additional session assets
Preserve optional supporting files:
Original microphone recording.
Raw or minimally processed camera recording.
Commentary transcription in JSON.
Commentary subtitles in SRT.
Commentary subtitles in WebVTT.
Session timeline.
Layout configuration.
Export configuration.
Technical metadata.
Diagnostic and processing reports.
Use MP4 as the default output container.
Use H.264 and AAC-LC as the default compatibility-oriented video and audio codecs.
Support MKV as an alternative container.
Offer H.265 and AV1 as optional codecs where supported and legally distributable.
Retain the original source video resolution by default, subject to user-configured limits and hardware capabilities.
Never automatically upscale a lower-resolution source.
Explicitly inform users when re-encoding, downscaling or codec conversion is necessary.
## 14. Project and session management
Implement non-destructive project management.
Each project must contain references to:
Original media source.
Camera recording.
Microphone recording.
Session playback events.
Timeline mappings.
PiP settings.
Audio processing settings.
Transcription.
Subtitles.
Export settings.
Allow users to:
Create projects.
Save and reopen projects.
Resume interrupted sessions where possible.
Duplicate projects.
Change export settings.
Re-render previously captured sessions.
Change camera overlay positioning.
Reprocess audio.
Regenerate subtitles.
Export individual assets.
Archive and restore projects.
Use a documented, versioned and portable project format.
Avoid unnecessary duplication of original media.
Allow users to optionally package all source assets into a self-contained project archive.
Provide automatic saving and crash recovery.
Never overwrite or modify original media files.
## 15. Hardware acceleration
Implement a hardware capability detection layer.
Evaluate and integrate relevant acceleration technologies:
Windows:
Media Foundation.
Direct3D.
NVIDIA NVENC/NVDEC.
Intel Quick Sync.
AMD hardware video acceleration.
Linux:
VA-API.
NVIDIA NVENC/NVDEC.
Intel Quick Sync where available.
V4L2.
PipeWire.
ALSA where appropriate.
macOS and iOS:
AVFoundation.
VideoToolbox.
Metal.
Core Audio.
Core ML or supported Metal acceleration for transcription.
Android:
CameraX or Camera2.
MediaCodec.
MediaExtractor.
AudioRecord.
AAudio where appropriate.
Supported GPU and neural acceleration technologies.
Implement reliable CPU fallback paths.
The application must remain functional without dedicated GPU hardware.
Do not assume that hardware acceleration is available merely because a compatible GPU is detected.
Probe actual codec and encoder capabilities at runtime.
Avoid loading entire videos into memory.
Use bounded queues, asynchronous processing, backpressure, streaming pipelines and efficient memory reuse.
Implement thermal and battery-aware processing on mobile devices.
## 16. User interface
Develop a modern, responsive and intuitive interface.
Support desktop, mobile, portrait and landscape layouts.
The main application should contain:
Project browser.
Video playback area.
Live reaction preview.
Recording controls.
Camera and microphone configuration.
Audio mixer.
Timeline.
Subtitle editor.
Picture-in-Picture editor.
Export wizard.
Processing queue.
Application settings.
Provide a simple recording mode for inexperienced users and an advanced mode exposing detailed configuration.
Include:
Dark mode.
Light mode.
Accessibility support.
Keyboard shortcuts.
Touch-friendly mobile controls.
Drag-and-drop file importing.
Configurable export presets.
Progress indicators.
Actionable error messages.
Prepare the application for internationalization.
Initial interface languages should include English, Spanish, Catalan and French.
Keep localization strings separate from application logic.
## 17. Command-line interface
Provide a native CLI for automation and headless processing.
The CLI should support commands equivalent to:
reactionstudio devices list
reactionstudio media inspect
reactionstudio project create
reactionstudio project validate
reactionstudio transcribe
reactionstudio subtitles export
reactionstudio audio mix
reactionstudio render
reactionstudio export
reactionstudio benchmark
reactionstudio diagnostics
Allow existing recordings and video sources to be imported and processed without launching the graphical application.
Provide machine-readable JSON output where appropriate.
Use consistent exit codes and structured error reporting.
Document CLI usage with practical examples.
## 18. Security and privacy
Apply secure-by-design principles.
Requirements:
No mandatory user registration.
No mandatory telemetry.
No mandatory cloud services.
No uploading videos, audio or transcripts without explicit user action.
No embedded credentials or API keys.
No unnecessary network access.
Least-privilege operating system permissions.
Explicit camera and microphone permission management.
Secure temporary file handling.
Input validation.
Safe handling of untrusted multimedia files.
Restricted Tauri capabilities.
Protection against command injection.
Protection against path traversal.
Protection against unsafe remote media URLs.
Dependency vulnerability scanning.
Secure software update mechanisms.
Explicit handling of unsafe Rust code and FFI boundaries.
Avoid constructing shell commands using untrusted strings.
Do not execute user-controlled media metadata as commands.
Do not commit private recordings, audio, subtitles, secrets, signing keys or personal data to GitHub.
Provide a privacy policy explaining that media processing is performed locally.
## 19. Reliability and performance
Recording integrity takes precedence over preview quality and live transcription.
Implement:
Disk-space monitoring.
Resource monitoring.
Camera disconnection handling.
Microphone disconnection handling.
Audio device changes.
Graceful recording termination.
Application crash recovery.
Interrupted export recovery.
Corrupt media detection.
Dropped-frame monitoring.
Audio drift detection.
Thermal monitoring where available.
Mobile application lifecycle handling.
Phone-call and audio-session interruption handling.
Export cancellation.
Use recoverable recording containers or fragmented recording strategies before finalizing MP4 files.
Use atomic writes for finalized project metadata and deliverables.
Preserve recoverable intermediate files after unexpected shutdowns.
Establish measurable performance targets:
Audio/video synchronization error below 40 milliseconds under normal supported operating conditions.
Reliable 1080p30 recording and playback on representative supported hardware.
4K processing on sufficiently capable hardware.
Memory usage bounded independently of source video duration.
Stable recording sessions lasting at least two hours, subject to storage, power and operating system limitations.
Benchmark actual performance instead of inventing or assuming results.
Publish performance results by platform and hardware configuration.
## 20. Testing strategy
Implement comprehensive automated testing.
Include:
Rust unit tests.
Integration tests.
End-to-end tests.
Multimedia pipeline tests.
Audio mixing tests.
Audio ducking tests.
Subtitle synchronization tests.
Timeline reconstruction tests.
Codec compatibility tests.
Memory consumption tests.
Security tests.
Cross-platform build tests.
UI tests.
Crash recovery tests.
Create deterministic synthetic video and audio fixtures.
Use visible frame counters, synchronized timestamps and generated audio tones to measure synchronization accuracy.
Test scenarios must include:
Continuous playback and recording.
Pausing the original video while commenting.
Pausing the entire recording session.
Seeking backward and forward.
Changing playback speed.
Switching cameras where supported.
Disconnecting microphones.
Running out of disk space.
Cancelling an export.
Recovering an interrupted session.
Recording for extended periods.
Exporting exactly three independent audio tracks.
Verifying the mixed track is the default.
Verifying commentary subtitles remain synchronized.
Testing audio ducking with known speech and background signals.
Use real hardware testing for camera, microphone and hardware encoder validation.
Do not treat simulated tests as proof that physical hardware works correctly.
Maintain a platform support matrix distinguishing implemented, tested, partially supported and unsupported features.
## 21. Open-source licensing
The entire application source code must be publicly available and open source.
Prefer Apache License 2.0 for original application code, subject to dependency compatibility.
Perform a full dependency licensing assessment before choosing the final project licence.
Pay particular attention to:
FFmpeg build configuration.
LGPL dependencies.
GPL dependencies.
Non-free codec components.
Codec patent and distribution considerations.
AI model licences.
Bundled fonts and media assets.
Mobile application distribution requirements.
Prefer an LGPL-compatible FFmpeg configuration when technically practical.
Do not distribute FFmpeg binaries built with non-free components.
Do not include proprietary SDKs or closed-source dependencies unless they are optional operating system or hardware interfaces and do not compromise the project's open-source requirements.
If a proposed dependency introduces incompatible obligations, replace it or explicitly document and resolve the conflict before distribution.
Generate:
LICENSE.
THIRD_PARTY_NOTICES.
Dependency licence inventory.
Software Bill of Materials (SBOM).
Do not assume that open-source code automatically eliminates codec patent or commercial distribution obligations.
## 22. GitHub repository
Publish the completed project to my GitHub account.
GitHub owner: JasonEamesLamarca
Proposed repository name: ReactionStudio
Proposed repository URL:
https://github.com/JasonEamesLamarca/ReactionStudio
Use GitHub CLI where appropriate.
Verify the authenticated GitHub identity before creating or publishing the repository.
If the repository does not exist, create it as a public repository.
If it already exists, inspect its contents and preserve existing work.
Do not overwrite unrelated repositories or force-push existing branches.
Use meaningful commits and maintain a clean Git history.
Include the following documentation and repository files:
README.md.
CLAUDE.md.
AGENTS.md.
LICENSE.
CHANGELOG.md.
CONTRIBUTING.md.
CODE_OF_CONDUCT.md.
SECURITY.md.
PRIVACY.md.
THIRD_PARTY_NOTICES.md.
ROADMAP.md.
ARCHITECTURE.md.
PLATFORM_SUPPORT.md.
BUILD.md.
TESTING.md.
User documentation.
Developer documentation.
Architecture diagrams.
Screenshots.
Issue templates.
Pull request templates.
Document installation and build instructions for every supported platform.
Include instructions for building from source without relying on paid services.
If authentication or repository creation is unavailable, complete the local repository and provide the exact remaining publication commands.
Never claim publication succeeded without verifying the remote repository.
## 23. CI/CD and distribution
Implement GitHub Actions workflows for:
Rust formatting.
Clippy.
Unit and integration testing.
Frontend testing.
Dependency auditing.
Licence compliance.
Security scanning.
SBOM generation.
Cross-platform compilation.
Release artifact generation.
Artifact integrity verification.
Automated release notes.
Target distribution formats:
Windows:
MSI or NSIS installer.
Portable ZIP package.
x86-64 and ARM64 builds where supported.
Linux:
AppImage.
DEB package.
Optional RPM package.
Portable tar.gz archive.
macOS:
DMG.
Application bundle.
Intel and Apple Silicon support.
Android:
APK.
AAB for optional Play Store publication.
iOS:
Xcode project.
Documented device installation.
Signed IPA when appropriate signing credentials are provided.
TestFlight or App Store distribution readiness.
Implement reproducible builds wherever practical.
Pin dependencies and build tool versions.
Publish SHA-256 checksums for release artifacts.
Use semantic versioning.
Do not require paid code-signing certificates or developer subscriptions to compile the open-source project.
Clearly document where platform signing, notarization, developer enrollment or store distribution costs may be unavoidable.
Do not claim unsigned applications are equivalent to officially signed and distributed applications.
## 24. Agent orchestration
Use Claude Code subagents or agent teams, depending on the capabilities available in the installed Claude Code version.
Parallelize independent workstreams to reduce implementation time and token consumption.
Assign specialized responsibilities:
Agent 1 — Principal architect:Own architecture, technical decisions, shared interfaces and integration.
Agent 2 — Rust multimedia engineer:Implement playback, decoding, capture, encoding and export.
Agent 3 — Audio engineer:Implement microphone capture, synchronization, echo cancellation, ducking and multi-track audio.
Agent 4 — AI engineer:Implement transcription, model management, voice activity detection and subtitles.
Agent 5 — Desktop platform engineer:Implement Windows, Linux and macOS integrations.
Agent 6 — Mobile platform engineer:Implement iOS and Android integrations.
Agent 7 — UI/UX engineer:Implement the responsive user interface and project workflows.
Agent 8 — QA and performance engineer:Implement automated testing, benchmarks and acceptance verification.
Agent 9 — Security and licensing engineer:Review security, dependencies, privacy and open-source compliance.
Agent 10 — DevOps and documentation engineer:Implement GitHub workflows, packaging, releases and documentation.
These roles are responsibilities, not a requirement to keep ten agents active simultaneously.
Create agents only when independent work can genuinely proceed in parallel.
Use isolated Git worktrees or equivalent isolation to prevent concurrent modifications to the same files.
Define interfaces and ownership boundaries before parallel implementation begins.
Use smaller or cheaper models for mechanical tasks when configurable.
Reserve higher-capability models for architecture, multimedia synchronization, complex debugging and security-sensitive implementation.
Maintain a shared implementation plan and decision log.
Avoid duplicate research, repeated repository scans and unnecessary context consumption.
Use CLAUDE.md as the persistent project instruction file.
Review agent output before integration.
Never merge untested code solely because an agent reports completion.
## 25. Implementation roadmap
Execute the project incrementally.
### Phase 0 — Discovery and feasibility
Inspect the development environment.
Verify available compilers and SDKs.
Review current dependency versions.
Validate licences.
Define architecture.
Establish multimedia performance benchmarks.
Prove simultaneous video playback, camera capture and microphone capture.
Validate multi-track MP4 export.
Assess iOS and Android integration feasibility.
Do not commit to an architecture until these critical capabilities have been evaluated.
### Phase 1 — Functional desktop MVP
Implement:
Local video playback.
Camera capture.
Microphone capture.
Synchronized session recording.
Standalone reaction export.
Composite PiP export.
Three independent audio tracks.
Offline commentary transcription.
Subtitle generation.
Prioritize Linux and Windows for initial functional implementation, while maintaining portable interfaces.
### Phase 2 — Advanced multimedia capabilities
Implement:
Intelligent audio ducking.
Echo cancellation.
Non-destructive project management.
Advanced timeline reconstruction.
Hardware acceleration.
Configurable PiP layouts.
Subtitle editing.
Crash recovery.
### Phase 3 — Cross-platform expansion
Implement and validate:
macOS support.
Android support.
iOS support.
Native camera and audio integration.
Mobile application lifecycle management.
ARM64 support.
Platform-specific acceleration.
### Phase 4 — Production readiness
Complete:
Security reviews.
Dependency licence reviews.
Automated testing.
Performance optimization.
Packaging.
Documentation.
Accessibility.
Localization.
GitHub publication.
Release management.
Maintain a working build after every implementation phase.
## 26. Definition of done
The project is considered complete only when the following conditions are satisfied:
Users can load and watch a video.
Users can simultaneously record camera video and microphone commentary.
Recording and playback remain synchronized.
Playback pauses, seeks and speed changes are correctly reconstructed.
The standalone reaction video can be exported.
The composite PiP video can be exported.
The composite contains exactly three independently selectable audio streams.
The original audio stream contains no added commentary.
The commentary stream contains no intentionally mixed original audio.
The mixed audio stream prioritizes commentary.
The mixed audio stream is the default playback stream.
Commentary can be transcribed locally.
Synchronized subtitles can be exported and embedded.
Previously recorded sessions can be reopened and re-rendered.
The application does not modify original media files.
Recording sessions can be recovered after supported interruption scenarios.
Supported platforms can build from the documented source code.
Automated tests validate mandatory multimedia requirements.
Security and licensing reviews are completed.
The complete source code and documentation are published to the specified public GitHub repository.
A platform must not be described as fully supported until its mandatory functionality has been tested on that platform.
## 27. Execution instructions
Begin by inspecting the current development environment and repository.
Create a detailed implementation plan and dependency graph.
Make reasonable technical decisions autonomously and document them.
Ask for user intervention only when credentials, hardware access, signing certificates, platform SDKs or materially significant product decisions make progress impossible.
Do not stop after generating documentation or scaffolding.
Implement functional code, execute tests, investigate failures, correct defects and validate the resulting application.
Do not leave mandatory functionality as pseudocode, empty implementations, TODO placeholders or mock integrations.
If the current environment cannot build or test a target platform, implement the relevant code and CI workflows where possible, explicitly document the limitation and continue with other work.
Never fabricate test results, benchmark measurements, successful builds or publication status.
Maintain an implementation status report containing:
Completed features.
In-progress features.
Remaining features.
Known defects.
Platform limitations.
Test results.
Performance measurements.
Architecture decisions.
Security findings.
Licensing findings.
External prerequisites.
Remaining user actions.
At the end of implementation, provide a final report with the GitHub repository URL, release artifacts, build instructions, supported platforms, verification results and any unresolved limitations.
The overriding priorities are recording reliability, synchronization accuracy, audio quality, performance, privacy, portability, maintainability and complete open-source availability.
Begin implementation immediately.

