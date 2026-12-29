<p align="center">
  <img src="desktop/aniplayer.svg" width="88" height="88" alt="AniPlayer" />
</p>

<h1 align="center">AniPlayer</h1>

<p align="center">
  Desktop and mobile anime player with interactive subtitles, contextual hover translator, on-device Whisper speech transcription, and FSRS-4.5 language learning for English & Japanese.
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

## Downloads

Prebuilt binaries for all platforms are automatically built and published under **[Releases](https://github.com/gamama926-ai/aniplayer/releases/latest)**.

| Platform | Architecture | Release File | Requirements |
|---|---|---|---|
| **Linux** | `x86_64` | `aniplayer-linux-x86_64.tar.gz` | GStreamer 1.0 (`gstreamer1-plugins-good/bad/ugly`) and `ffmpeg` |
| **Windows** | `x86_64` | `aniplayer-windows-x86_64.zip` | Extract and run `aniplayer.exe` (GStreamer Runtime required) |
| **macOS** | Apple Silicon (`arm64`) / Intel (`x86_64`) | `aniplayer-macos-arm64.tar.gz` / `aniplayer-macos-x86_64.tar.gz` | `brew install gstreamer ffmpeg` |
| **Android** | `arm64-v8a` + `x86_64` | `aniplayer-android.apk` | Android 8.0+ (API 26), includes native `whisper.cpp` |

---

## Features

### Desktop Player (Linux / Windows / macOS)
- **Audio & Subtitles:** instant switching between RU Dub (AniLibria), ENG Dub, and Original Japanese audio with subtitles.
- **Interactive Subtitles:** hover any English or Japanese word for contextual translation, alternative meanings, and idioms; click to save to your dictionary without inflected duplicates (automatic lemmatization).
- **Real Episode Audio Clips:** clicking a subtitle word asynchronously captures a short audio clip from the episode and saves the exact timestamp so you can jump back to the scene in one click.
- **Playback Comfort:** background next-episode preloading, batch season downloads (up to 2 concurrent jobs), OP/ED skip, image sharpness presets, and voice/BGM audio balance.
- **Integrations:** AniList, Shikimori, Discord Rich Presence, and Linux MPRIS media controls.

### Language Learning (EN / JP)
- **Spaced Repetition (FSRS-4.5):** 4 rating levels (`Again`, `Hard`, `Good`, `Easy`) with next-interval previews.
- **Separate Language Tracks:** dedicated sessions and statistics for **English** and **Japanese**.
- **8 Practice Modes:** Flashcards, Contextual Cloze, Listening, Sentence Builder, Typing (with typo tolerance and auto-focus), Multiple Choice, Match Pairs, and 60s Sprint.
- **Audio Playback:** plays the captured anime voice clip when available, or cached TTS with background next-card prefetching.

### Local Wi-Fi Sync (PC ↔ Android)
- Devices on the same router discover each other automatically via **UDP broadcast (`47777`)** and merge vocabulary, watch history, and bookmarks over local HTTP (`47778..47788`) — no cloud or accounts required.
- Built-in mobile web companion accessible from any phone browser via the local address shown in **Settings → Integrations**.

### Android App (`android-app/`)
- Native client built with **Kotlin + Jetpack Compose + Media3 (ExoPlayer)**.
- Catalog, search, HLS playback, EN/JP flashcard training with system TTS, and 1-tap Wi-Fi sync with PC.
- **On-Device Whisper (`whisper.cpp`):** download and switch between 5 GGML models (`Tiny`, `Base`, `Small Q5_1`, `Small FP16`, `Large-v3 Turbo Q5_0`) directly in **Settings** for offline speech-to-subtitle transcription.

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
