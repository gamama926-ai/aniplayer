<p align="center">
  <img src="desktop/aniplayer.svg" width="88" height="88" alt="AniPlayer" />
</p>

<h1 align="center">AniPlayer</h1>

<p align="center">
  Cross-platform desktop &amp; mobile anime player with interactive subtitles, contextual word &amp; sentence translator, on-device Whisper speech transcription, and FSRS-4.5 language learning for English &amp; Japanese.
</p>

<p align="center">
  <strong>English</strong> &nbsp;|&nbsp; <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/gamama926-ai/aniplayer/releases/latest"><img src="https://img.shields.io/github/v/release/gamama926-ai/aniplayer?style=flat-square&color=e5484d&label=Release" alt="Release" /></a>
  <a href="https://github.com/gamama926-ai/aniplayer/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/gamama926-ai/aniplayer/release.yml?style=flat-square&label=Builds" alt="Builds" /></a>
  <img src="https://img.shields.io/badge/Platforms-Linux%20%7C%20Windows%20%7C%20macOS%20%7C%20Android-1f242e?style=flat-square" alt="Platforms" />
</p>

---

## Screenshots

### Desktop (Linux / Windows / macOS)

<p align="center">
  <img src="docs/screenshots/desktop-home.png" alt="AniPlayer Desktop Home" width="860" />
</p>

### Android (Glass UI, Player & 12 Themes)

<p align="center">
  <img src="docs/screenshots/android-home.png" alt="AniPlayer Android Home" width="250" />
  &nbsp;&nbsp;
  <img src="docs/screenshots/android-player.png" alt="AniPlayer Android Player" width="250" />
  &nbsp;&nbsp;
  <img src="docs/screenshots/android-settings.png" alt="AniPlayer Android Themes & Settings" width="250" />
</p>

---

## Downloads

Prebuilt binaries for all platforms are automatically built and published under **[Releases](https://github.com/gamama926-ai/aniplayer/releases/latest)**.

| Platform | Architecture | Release File | Requirements |
|---|---|---|---|
| **Linux** | `x86_64` | `aniplayer-linux-x86_64.tar.gz` | GStreamer 1.0 (`gstreamer1-plugins-good/bad/ugly`) and `ffmpeg` |
| **Windows** | `x86_64` | `aniplayer-windows-x86_64.zip` | Extract and run `aniplayer.exe` (GStreamer Runtime required) |
| **macOS** | Apple Silicon (`arm64`) / Intel (`x86_64`) | `aniplayer-macos-arm64.tar.gz` / `aniplayer-macos-x86_64.tar.gz` | `brew install gstreamer ffmpeg` |
| **Android** | `arm64-v8a` + `x86_64` | `aniplayer-android.apk` | Android 8.0+ (API 26), includes native ARM64-optimized `whisper.cpp` |

---

## Features

### Multi-Source Streaming & Audio Switching
- **Instant Audio Switching:** switch seamlessly between **RU Dub** (AniLibria, 3 auto-fallback mirrors), **ENG Dub**, and **Original Japanese** + subtitles.
- **Direct ENG Dub + Universal Multi-Proxy:** built-in direct **KickAssAnime (KAA)** client plus automatic fallback across **Anivexa-API**, **HiAnime / AniWatch API**, **Kuhi**, and **AllAnime** proxies with strict season & release-year matching (`±1` year).
- **Real Server Quality Selection:** detects actual HLS video resolutions from the stream (`Авто` / `1080p` / `720p` / `480p`).

### Interactive Subtitles & On-Device Whisper ASR
- **Desktop:** hover any English or Japanese word for contextual translation, alternative meanings, and idioms; click to save to your dictionary without inflected duplicates (automatic lemmatization) and capture a real voice clip from the episode.
- **Android:** long-press any subtitle word to translate both the word and full sentence right inside the video player (works in fullscreen too); triple-tap to save straight to your vocabulary with a toast confirmation.
- **On-Device Whisper (`whisper.cpp`):** ARM64 FP16 + DotProd optimized native transcription with zero-OOM streaming audio decoding, background resumable model downloads (`Tiny`, `Base`, `Small Q5_1`, `Small FP16`, `Large-v3 Turbo Q5_0`), explicit source language & English translation toggle, and disk SRT caching.

### Language Learning (EN / JP · FSRS-4.5)
- **Spaced Repetition (FSRS-4.5):** 4 rating levels (`Again`, `Hard`, `Good`, `Easy`) with next-interval previews.
- **Separate Language Tracks:** dedicated sessions and statistics for **English** and **Japanese**.
- **8 Practice Modes:** Flashcards, Contextual Cloze, Listening, Sentence Builder, Typing (with typo tolerance and auto-focus), Multiple Choice, Match Pairs, and 60s Sprint.

### Local Wi-Fi Sync (PC ↔ Android)
- Devices on the same router discover each other automatically via **UDP broadcast (`47777`)** and merge vocabulary, watch history, and bookmarks over local HTTP (`47778..47788`) — no cloud or accounts required.
- Built-in mobile web companion accessible from any phone browser via the local address shown in **Settings → Integrations**.

### Android App (`android-app/`)
- Native **Kotlin + Jetpack Compose + Media3 (ExoPlayer)** with frosted glassmorphism UI, ambient theme aura, floating dock, and **12 themes** (dark, OLED, high-contrast, light).
- Adaptive layout for narrow phones, landscape split-screen, foldables, tablets, display cutouts, and Picture-in-Picture (PiP).
- Touch gestures: double-tap `±10s` seek, vertical swipe for brightness (left) and volume (right), OP/ED skip, and offline episode downloads.

---

## Build from Source

### Desktop (Rust)
```bash
cd rust-app
cargo build --release
```

### Android (Gradle + NDK + `whisper.cpp`)
```bash
git clone --depth 1 https://github.com/ggerganov/whisper.cpp.git android-app/app/src/main/cpp/whisper.cpp
cd android-app
gradle assembleDebug
```
The compiled APK will be generated at `android-app/app/build/outputs/apk/debug/app-debug.apk`.
