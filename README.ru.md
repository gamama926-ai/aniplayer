<p align="center">
  <img src="desktop/aniplayer.svg" width="88" height="88" alt="AniPlayer" />
</p>

<h1 align="center">AniPlayer</h1>

<p align="center">
  Десктопный и мобильный аниме-плеер с интерактивными субтитрами, переводчиком, локальной транскрибацией речи (Whisper) и интервальным обучением английскому и японскому языкам.
</p>

<p align="center">
  <a href="README.md">English</a> &nbsp;|&nbsp; <strong>Русский</strong>
</p>

<p align="center">
  <a href="https://github.com/gamama926-ai/aniplayer/releases/latest"><img src="https://img.shields.io/github/v/release/gamama926-ai/aniplayer?style=flat-square&color=e5484d&label=Release" alt="Release" /></a>
  <a href="https://github.com/gamama926-ai/aniplayer/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/gamama926-ai/aniplayer/release.yml?style=flat-square&label=Builds" alt="Builds" /></a>
  <img src="https://img.shields.io/badge/Platforms-Linux%20%7C%20Windows%20%7C%20macOS%20%7C%20Android-1f242e?style=flat-square" alt="Platforms" />
</p>

---

## Скачать готовые сборки

Все готовые файлы автоматически собираются и публикуются в разделе **[Releases](https://github.com/gamama926-ai/aniplayer/releases/latest)**.

| Платформа | Архитектура | Файл | Что нужно для запуска |
|---|---|---|---|
| **Linux** | `x86_64` | `aniplayer-linux-x86_64.tar.gz` | GStreamer 1.0 (`gstreamer1-plugins-good/bad/ugly`) и `ffmpeg` |
| **Windows** | `x86_64` | `aniplayer-windows-x86_64.zip` | Распаковать архив, запустить `aniplayer.exe` (GStreamer Runtime) |
| **macOS** | Apple Silicon (`arm64`) / Intel (`x86_64`) | `aniplayer-macos-arm64.tar.gz` / `aniplayer-macos-x86_64.tar.gz` | `brew install gstreamer ffmpeg` |
| **Android** | `arm64-v8a` + `x86_64` | `aniplayer-android.apk` | Android 8.0+ (API 26), включает нативный `whisper.cpp` |

---

## Возможности

### Плеер (Linux / Windows / macOS)
- **Озвучка и субтитры:** быстрое переключение RU Dub (AniLibria), ENG Dub и Оригинал + субтитры.
- **Интерактивные субтитры:** наведение на английское или японское слово показывает контекстный перевод, альтернативные значения и идиомы; клик добавляет слово в словарь без дублей (лемматизация).
- **Аудиоклипы из серий:** при сохранении слова в фоне вырезается короткий фрагмент голоса из серии и сохраняется таймкод для возврата к сцене в 1 клик.
- **Удобство просмотра:** фоновая предзагрузка следующей серии, пакетное скачивание сезона (до 2 потоков), пропуск OP/ED, пресеты чёткости и баланс голоса/BGM.
- **Интеграции:** AniList, Shikimori, Discord Rich Presence, MPRIS (Linux).

### Обучение языкам (EN / JP)
- **Интервальное повторение (FSRS-4.5):** 4 оценки (`Снова`, `Трудно`, `Хорошо`, `Легко`) с предпросмотром интервалов.
- **Отдельные сессии:** переключение между **Английским** и **Японским**.
- **8 режимов:** Карточки, В контексте (Cloze), Аудирование, Сборка фразы, Правописание (с допуском опечаток и автофокусом), Выбор, Пары, Спринт 60с.
- **Озвучка:** живой клип из серии (если записан) или кэшированный TTS с предзагрузкой следующей карточки.

### Локальная синхронизация по Wi-Fi (ПК ↔ Android)
- Устройства на одном роутере находят друг друга через **UDP broadcast (`47777`)** и объединяют словарь, историю и закладки по локальному HTTP (`47778..47788`) без облака и аккаунтов.
- Встроенный мобильный веб-компаньон открывается в браузере телефона по локальному адресу из **Настройки → Интеграции**.

### Android (`android-app/`)
- Нативное приложение на **Kotlin + Jetpack Compose + Media3 (ExoPlayer)**.
- Каталог, поиск, просмотр HLS, обучение (EN / JP + системный TTS) и Wi-Fi синхронизация с ПК.
- **Локальный Whisper (`whisper.cpp`):** в разделе **Настройки** можно скачать и выбрать любую модель (`Tiny`, `Base`, `Small Q5_1`, `Small FP16`, `Large-v3 Turbo Q5_0`) для распознавания речи на устройстве.

---

## Сборка из исходников

### ПК (Rust)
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
Готовый APK появится в `android-app/app/build/outputs/apk/debug/app-debug.apk`.
