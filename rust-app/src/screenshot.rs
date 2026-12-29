use image::RgbaImage;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn pictures_dir() -> PathBuf {
    let base = std::env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Pictures")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Pictures")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AniPlayer")
}

fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim().trim_matches('_').replace(' ', "_");
    if trimmed.is_empty() {
        "anime".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub fn save_rgba_png(
    title: &str,
    episode: u32,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
) -> Result<String, String> {
    if width == 0 || height == 0 {
        return Err("Нет видеокадра для скриншота".to_string());
    }
    let expected = width * height * 4;
    if rgba.len() < expected {
        return Err("Неполный буфер кадра".to_string());
    }
    let dir = pictures_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку: {e}"))?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let fname = format!("{}_ep{}_{}.png", sanitize_filename(title), episode, ts);
    let path = dir.join(&fname);

    let mut data = rgba;
    data.truncate(expected);
    let img = RgbaImage::from_raw(width as u32, height as u32, data)
        .ok_or_else(|| "Не удалось собрать PNG-кадр".to_string())?;
    img.save(&path)
        .map_err(|e| format!("Ошибка сохранения PNG: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}
