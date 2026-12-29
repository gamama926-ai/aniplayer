mod api;
mod app;
mod asr;
mod cache;
mod discord;
mod downloader;
mod enhancer;
mod icons;
mod images;
mod models;
mod mpris;
mod player;
mod proxy;
mod screenshot;
mod state;
mod subtitles;
mod sync;
mod theme;
mod translate;
mod tts;
mod vocab;
mod vocab_ui;

use eframe::egui;
use std::fs;
use std::sync::Arc;

fn try_load_font(fonts: &mut egui::FontDefinitions, key: &str, paths: &[&str]) -> bool {
    for path in paths {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert(key.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            return true;
        }
    }
    false
}

fn load_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let has_reg = try_load_font(
        &mut fonts,
        "noto_regular",
        &[
            "/usr/share/fonts/adwaita-sans-fonts/AdwaitaSans-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        ],
    );
    let has_med = try_load_font(
        &mut fonts,
        "noto_medium",
        &[
            "/usr/share/fonts/google-noto/NotoSans-Medium.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        ],
    );
    let has_semi = try_load_font(
        &mut fonts,
        "noto_semibold",
        &[
            "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        ],
    );
    let has_bold = try_load_font(
        &mut fonts,
        "noto_bold",
        &[
            "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        ],
    );

    if has_reg {
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "noto_regular".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("noto_regular".to_owned());
    }

    // Japanese / CJK fallback so JP subtitles & vocab words do not render as tofu
    let has_cjk = try_load_font(
        &mut fonts,
        "cjk",
        &[
            "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Medium.ttc",
            "/usr/share/fonts/google-droid-sans-fonts/DroidSansFallbackFull.ttf",
        ],
    );
    if has_cjk {
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("cjk".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("cjk".to_owned());
    }

    let register_family = |fonts: &mut egui::FontDefinitions, name: &str, primary: &str, fallback: &str| {
        let mut chain = vec![primary.to_owned()];
        if fallback != primary && fonts.font_data.contains_key(fallback) {
            chain.push(fallback.to_owned());
        }
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional) {
            for f in prop {
                if !chain.contains(f) {
                    chain.push(f.clone());
                }
            }
        }
        fonts
            .families
            .insert(egui::FontFamily::Name(name.into()), chain);
    };

    if has_med {
        register_family(&mut fonts, "medium", "noto_medium", "noto_regular");
    }
    if has_semi {
        register_family(&mut fonts, "sub", "noto_semibold", "noto_regular");
    }
    if has_bold {
        register_family(&mut fonts, "bold", "noto_bold", "noto_regular");
    }

    ctx.set_fonts(fonts);
}

fn load_app_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create tokio runtime");
    let handle = rt.handle().clone();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AniPlayer")
        .with_app_id("aniplayer")
        .with_inner_size([1360.0_f32, 860.0_f32])
        .with_min_inner_size([840.0_f32, 560.0_f32]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "AniPlayer",
        options,
        Box::new(move |cc| {
            load_system_fonts(&cc.egui_ctx);
            let app = app::AniPlayerApp::new(cc.egui_ctx.clone(), handle);
            theme::apply_theme(&cc.egui_ctx, app.current_theme());
            Ok(Box::new(app))
        }),
    )
}
