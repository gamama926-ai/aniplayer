<p align="center">
  <img src="desktop/aniplayer.svg" width="88" height="88" alt="AniPlayer" />
</p>

<h1 align="center">AniPlayer</h1>

<p align="center">
  Кроссплатформенный десктопный и мобильный аниме-плеер с интерактивными субтитрами, контекстным переводчиком слов и фраз, локальной транскрибацией речи (Whisper) и интервальным обучением английскому и японскому языкам (FSRS-4.5).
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

## Скриншоты

### ПК (Linux / Windows / macOS)

<p align="center">
  <img src="docs/screenshots/desktop-home.png" alt="AniPlayer Desktop Home" width="860" />
</p>

### Android (Glass UI, плеер и 12 тем)

<p align="center">
  <img src="docs/screenshots/android-home.png" alt="AniPlayer Android Главная" width="250" />
  &nbsp;&nbsp;
  <img src="docs/screenshots/android-player.png" alt="AniPlayer Android Плеер" width="250" />
  &nbsp;&nbsp;
  <img src="docs/screenshots/android-settings.png" alt="AniPlayer Android Темы и настройки" width="250" />
</p>

---

## Скачать готовые сборки

Все готовые файлы автоматически собираются и публикуются в разделе **[Releases](https://github.com/gamama926-ai/aniplayer/releases/latest)**.

| Платформа | Архитектура | Файл | Что нужно для запуска |
|---|---|---|---|
| **Linux** | `x86_64` | `aniplayer-linux-x86_64.tar.gz` | GStreamer 1.0 (`gstreamer1-plugins-good/bad/ugly`) и `ffmpeg` |
| **Windows** | `x86_64` | `aniplayer-windows-x86_64.zip` | Распаковать архив, запустить `aniplayer.exe` (GStreamer Runtime) |
| **macOS** | Apple Silicon (`arm64`) / Intel (`x86_64`) | `aniplayer-macos-arm64.tar.gz` / `aniplayer-macos-x86_64.tar.gz` | `brew install gstreamer ffmpeg` |
| **Android** | `arm64-v8a` + `x86_64` | `aniplayer-android.apk` | Android 8.0+ (API 26), включает нативный ARM64 `whisper.cpp` |

---

## Возможности

### Мульти-источники и переключение озвучек
- **Мгновенная смена озвучки:** **RU Дубляж** (AniLibria, 3 зеркала с автопереключением), **ENG Dub** и **Оригинал + субтитры**.
- **Прямой ENG Dub + универсальный мульти-прокси:** встроенный прямой клиент **KickAssAnime (KAA)** и автоматический фоллбэк по прокси (**Anivexa-API**, **HiAnime / AniWatch API**, **Kuhi**, **AllAnime**) со строгой проверкой номера сезона и года выпуска (`±1` год).
- **Реальное качество видео:** список разрешений (`Авто` / `1080p` / `720p` / `480p`) читается напрямую из HLS-потока сервера.

### Интерактивные субтитры и локальный ИИ Whisper
- **ПК:** наведение на английское или японское слово показывает контекстный перевод, альтернативные значения и идиомы; клик сохраняет слово в словарь без дублей (лемматизация) и вырезает аудиоклип из серии.
- **Android:** долгое нажатие на слово в субтитрах показывает перевод слова и всего предложения прямо поверх видео (в том числе в полном экране); тройной тап мгновенно сохраняет слово в словарь.
- **Локальный Whisper (`whisper.cpp`):** нативная сборка под ARM64 (`FP16 + DotProd`), потоковый декодер аудио без OOM (<256 КБ heap), фоновая докачиваемая загрузка моделей (`Tiny`, `Base`, `Small Q5_1`, `Small FP16`, `Large-v3 Turbo Q5_0`), выбор языка и перевода в EN прямо в шторке субтитров, кэш SRT на диске.

### Обучение языкам (EN / JP · FSRS-4.5)
- **Интервальное повторение (FSRS-4.5):** 4 оценки (`Снова`, `Трудно`, `Хорошо`, `Легко`) с предпросмотром интервалов.
- **Отдельные треки:** переключение между **Английским** и **Японским**.
- **8 режимов:** Карточки, В контексте (Cloze), Аудирование, Сборка фразы, Правописание (с допуском опечаток и автофокусом), Выбор, Пары, Спринт 60с.

### Локальная синхронизация по Wi-Fi (ПК ↔ Android)
- Устройства на одном роутере находят друг друга через **UDP broadcast (`47777`)** и объединяют словарь, историю и закладки по локальному HTTP (`47778..47788`) без облака и аккаунтов.
- Встроенный мобильный веб-компаньон открывается в браузере телефона по локальному адресу из **Настройки → Интеграции**.

### Android (`android-app/`)
- Нативное приложение на **Kotlin + Jetpack Compose + Media3 (ExoPlayer)** с Glass UI, фоновой аурой, плавающей нижней панелью и **12 темами** (тёмные, OLED, контрастная, светлая).
- Адаптивная вёрстка под узкие экраны, ландшафтный split-режим, складные смартфоны, планшеты, вырезы камер и режим «Картинка в картинке» (PiP).
- Жесты в плеере: двойной тап `±10с`, вертикальные свайпы яркости и громкости, пропуск OP/ED и офлайн-загрузка серий.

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
