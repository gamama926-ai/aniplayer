use crate::models::AppTheme;
use eframe::egui::{self, Color32};

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct Palette {
    pub bg: Color32,             // Wallfor: canvas
    pub topbar: Color32,         // Wallfor: shell (header + sidebar)
    pub surface: Color32,        // Wallfor: surface (cards)
    pub surface_2: Color32,      // Wallfor: raised (selected row, switch track)
    pub surface_3: Color32,      // Wallfor: hover
    pub border: Color32,         // Wallfor: line (1px hairline)
    pub border_strong: Color32,  // Wallfor: focus/strong hairline
    pub text: Color32,           // Wallfor: text
    pub muted: Color32,          // Wallfor: secondary
    pub muted_dim: Color32,      // Wallfor: muted
    pub accent: Color32,         // Wallfor: accent
    pub accent_hover: Color32,   // Wallfor: primaryHover
    pub accent_fg: Color32,      // Text on solid accent
    pub accent_surface: Color32, // Wallfor: accentSurface (soft tinted active fill)
    pub success: Color32,
    pub warning: Color32,        // Wallfor: warn
    pub bad_red: Color32,        // Wallfor: danger
    pub is_light: bool,
}

impl Palette {
    pub fn for_theme(theme: AppTheme) -> Self {
        match theme {
            // Linear (awesome-design-md: linear.app/DESIGN.md)
            AppTheme::Linear => Self {
                bg: Color32::from_rgb(0x08, 0x09, 0x0a),
                topbar: Color32::from_rgb(0x0c, 0x0d, 0x0f),
                surface: Color32::from_rgb(0x0f, 0x10, 0x11),
                surface_2: Color32::from_rgb(0x16, 0x17, 0x1a),
                surface_3: Color32::from_rgb(0x1e, 0x20, 0x24),
                border: Color32::from_rgb(0x23, 0x25, 0x2a),
                border_strong: Color32::from_rgb(0x34, 0x36, 0x3e),
                text: Color32::from_rgb(0xf7, 0xf8, 0xf8),
                muted: Color32::from_rgb(0x8a, 0x8f, 0x98),
                muted_dim: Color32::from_rgb(0x62, 0x66, 0x6d),
                accent: Color32::from_rgb(0x5e, 0x6a, 0xd2),
                accent_hover: Color32::from_rgb(0x82, 0x8f, 0xff),
                accent_fg: Color32::WHITE,
                accent_surface: Color32::from_rgb(0x19, 0x1c, 0x33),
                success: Color32::from_rgb(0x27, 0xa6, 0x44),
                warning: Color32::from_rgb(0xf2, 0x99, 0x4a),
                bad_red: Color32::from_rgb(0xe5, 0x48, 0x4d),
                is_light: false,
            },
            // Raycast (awesome-design-md: raycast/DESIGN.md)
            AppTheme::Raycast => Self {
                bg: Color32::from_rgb(0x07, 0x08, 0x0a),
                topbar: Color32::from_rgb(0x0c, 0x0d, 0x0f),
                surface: Color32::from_rgb(0x10, 0x11, 0x13),
                surface_2: Color32::from_rgb(0x17, 0x18, 0x1b),
                surface_3: Color32::from_rgb(0x21, 0x23, 0x27),
                border: Color32::from_rgb(0x24, 0x27, 0x28),
                border_strong: Color32::from_rgb(0x3a, 0x3d, 0x42),
                text: Color32::from_rgb(0xf4, 0xf4, 0xf6),
                muted: Color32::from_rgb(0x9c, 0x9c, 0x9d),
                muted_dim: Color32::from_rgb(0x6a, 0x6b, 0x6c),
                accent: Color32::from_rgb(0xff, 0x61, 0x61),
                accent_hover: Color32::from_rgb(0xff, 0x7d, 0x7d),
                accent_fg: Color32::from_rgb(0x0d, 0x0d, 0x0d),
                accent_surface: Color32::from_rgb(0x2e, 0x16, 0x18),
                success: Color32::from_rgb(0x59, 0xd4, 0x99),
                warning: Color32::from_rgb(0xff, 0xc5, 0x33),
                bad_red: Color32::from_rgb(0xff, 0x61, 0x61),
                is_light: false,
            },
            // Spotify (awesome-design-md: spotify/DESIGN.md)
            AppTheme::Spotify => Self {
                bg: Color32::from_rgb(0x12, 0x12, 0x12),
                topbar: Color32::from_rgb(0x0c, 0x0c, 0x0c),
                surface: Color32::from_rgb(0x18, 0x18, 0x18),
                surface_2: Color32::from_rgb(0x22, 0x22, 0x22),
                surface_3: Color32::from_rgb(0x2c, 0x2c, 0x2c),
                border: Color32::from_rgb(0x28, 0x28, 0x28),
                border_strong: Color32::from_rgb(0x46, 0x46, 0x46),
                text: Color32::WHITE,
                muted: Color32::from_rgb(0xb3, 0xb3, 0xb3),
                muted_dim: Color32::from_rgb(0x7c, 0x7c, 0x7c),
                accent: Color32::from_rgb(0x1e, 0xd7, 0x60),
                accent_hover: Color32::from_rgb(0x3b, 0xe4, 0x77),
                accent_fg: Color32::from_rgb(0x09, 0x09, 0x09),
                accent_surface: Color32::from_rgb(0x14, 0x2c, 0x1c),
                success: Color32::from_rgb(0x1e, 0xd7, 0x60),
                warning: Color32::from_rgb(0xff, 0xa4, 0x2b),
                bad_red: Color32::from_rgb(0xf3, 0x72, 0x7f),
                is_light: false,
            },
            // Exact palette from github.com/lomcly/wallfor (src/ui/qml/styles/Theme.qml)
            AppTheme::Wallfor => Self {
                bg: Color32::from_rgb(0x16, 0x17, 0x1a),
                topbar: Color32::from_rgb(0x1e, 0x20, 0x25),
                surface: Color32::from_rgb(0x1a, 0x1b, 0x1f),
                surface_2: Color32::from_rgb(0x26, 0x28, 0x2f),
                surface_3: Color32::from_rgb(0x2e, 0x31, 0x38),
                border: Color32::from_rgb(0x2c, 0x2e, 0x35),
                border_strong: Color32::from_rgb(0x3e, 0x42, 0x4b),
                text: Color32::from_rgb(0xf0, 0xf2, 0xf5),
                muted: Color32::from_rgb(0x9d, 0xa1, 0xab),
                muted_dim: Color32::from_rgb(0x6c, 0x71, 0x7d),
                accent: Color32::from_rgb(0x44, 0x93, 0xf8),
                accent_hover: Color32::from_rgb(0x64, 0xa7, 0xfb),
                accent_fg: Color32::from_rgb(0x16, 0x17, 0x1a),
                accent_surface: Color32::from_rgb(0x1b, 0x2c, 0x42),
                success: Color32::from_rgb(0x3f, 0xb9, 0x50),
                warning: Color32::from_rgb(0xd2, 0x99, 0x22),
                bad_red: Color32::from_rgb(0xf8, 0x51, 0x49),
                is_light: false,
            },
            AppTheme::WallforContrast => Self {
                bg: Color32::from_rgb(0x0e, 0x0f, 0x11),
                topbar: Color32::from_rgb(0x18, 0x19, 0x1d),
                surface: Color32::from_rgb(0x14, 0x15, 0x18),
                surface_2: Color32::from_rgb(0x22, 0x24, 0x29),
                surface_3: Color32::from_rgb(0x2a, 0x2d, 0x33),
                border: Color32::from_rgb(0x3e, 0x42, 0x49),
                border_strong: Color32::from_rgb(0x58, 0x5d, 0x67),
                text: Color32::WHITE,
                muted: Color32::from_rgb(0xd0, 0xd4, 0xdc),
                muted_dim: Color32::from_rgb(0x9a, 0xa0, 0xaa),
                accent: Color32::from_rgb(0x79, 0xb8, 0xff),
                accent_hover: Color32::from_rgb(0x9b, 0xca, 0xff),
                accent_fg: Color32::from_rgb(0x0e, 0x0f, 0x11),
                accent_surface: Color32::from_rgb(0x1b, 0x2d, 0x45),
                success: Color32::from_rgb(0x56, 0xd3, 0x64),
                warning: Color32::from_rgb(0xf5, 0xd0, 0x85),
                bad_red: Color32::from_rgb(0xff, 0x9b, 0x9b),
                is_light: false,
            },
            AppTheme::WallforLight => Self {
                bg: Color32::WHITE,
                topbar: Color32::from_rgb(0xef, 0xf1, 0xf4),
                surface: Color32::from_rgb(0xf6, 0xf8, 0xfa),
                surface_2: Color32::from_rgb(0xe6, 0xe9, 0xee),
                surface_3: Color32::from_rgb(0xdf, 0xe3, 0xe9),
                border: Color32::from_rgb(0xd8, 0xdc, 0xe2),
                border_strong: Color32::from_rgb(0xb8, 0xc0, 0xcb),
                text: Color32::from_rgb(0x1f, 0x23, 0x28),
                muted: Color32::from_rgb(0x57, 0x60, 0x6a),
                muted_dim: Color32::from_rgb(0x8c, 0x95, 0x9f),
                accent: Color32::from_rgb(0x09, 0x69, 0xda),
                accent_hover: Color32::from_rgb(0x08, 0x54, 0xb0),
                accent_fg: Color32::WHITE,
                accent_surface: Color32::from_rgb(0xdd, 0xf4, 0xff),
                success: Color32::from_rgb(0x1a, 0x7f, 0x37),
                warning: Color32::from_rgb(0x9a, 0x67, 0x00),
                bad_red: Color32::from_rgb(0xcf, 0x22, 0x2e),
                is_light: true,
            },
            AppTheme::Cinema => Self {
                bg: Color32::from_rgb(10, 12, 18),
                topbar: Color32::from_rgb(16, 20, 30),
                surface: Color32::from_rgb(19, 23, 34),
                surface_2: Color32::from_rgb(27, 32, 48),
                surface_3: Color32::from_rgb(38, 45, 66),
                border: Color32::from_rgb(35, 41, 59),
                border_strong: Color32::from_rgb(59, 69, 98),
                text: Color32::from_rgb(248, 250, 252),
                muted: Color32::from_rgb(148, 163, 184),
                muted_dim: Color32::from_rgb(100, 116, 139),
                accent: Color32::from_rgb(225, 29, 72),
                accent_hover: Color32::from_rgb(244, 63, 94),
                accent_fg: Color32::WHITE,
                accent_surface: Color32::from_rgb(52, 20, 34),
                success: Color32::from_rgb(34, 197, 94),
                warning: Color32::from_rgb(245, 158, 11),
                bad_red: Color32::from_rgb(239, 68, 68),
                is_light: false,
            },
            AppTheme::Graphite => Self {
                bg: Color32::from_rgb(13, 15, 18),
                topbar: Color32::from_rgb(20, 22, 27),
                surface: Color32::from_rgb(20, 23, 28),
                surface_2: Color32::from_rgb(29, 33, 41),
                surface_3: Color32::from_rgb(41, 47, 58),
                border: Color32::from_rgb(35, 39, 48),
                border_strong: Color32::from_rgb(72, 80, 96),
                text: Color32::from_rgb(243, 245, 248),
                muted: Color32::from_rgb(154, 162, 177),
                muted_dim: Color32::from_rgb(108, 115, 130),
                accent: Color32::from_rgb(243, 245, 248),
                accent_hover: Color32::WHITE,
                accent_fg: Color32::from_rgb(13, 15, 18),
                accent_surface: Color32::from_rgb(36, 40, 48),
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                bad_red: Color32::from_rgb(248, 102, 102),
                is_light: false,
            },
            AppTheme::Oled => Self {
                bg: Color32::BLACK,
                topbar: Color32::from_rgb(9, 9, 10),
                surface: Color32::from_rgb(12, 12, 13),
                surface_2: Color32::from_rgb(22, 22, 24),
                surface_3: Color32::from_rgb(34, 34, 38),
                border: Color32::from_rgb(36, 36, 40),
                border_strong: Color32::from_rgb(76, 76, 82),
                text: Color32::WHITE,
                muted: Color32::from_rgb(154, 154, 160),
                muted_dim: Color32::from_rgb(108, 108, 114),
                accent: Color32::WHITE,
                accent_hover: Color32::from_rgb(230, 230, 230),
                accent_fg: Color32::BLACK,
                accent_surface: Color32::from_rgb(30, 30, 34),
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                bad_red: Color32::from_rgb(255, 77, 77),
                is_light: false,
            },
            AppTheme::Cyber => Self {
                bg: Color32::from_rgb(10, 11, 20),
                topbar: Color32::from_rgb(16, 18, 32),
                surface: Color32::from_rgb(19, 21, 38),
                surface_2: Color32::from_rgb(28, 31, 56),
                surface_3: Color32::from_rgb(40, 44, 78),
                border: Color32::from_rgb(38, 42, 72),
                border_strong: Color32::from_rgb(68, 74, 120),
                text: Color32::from_rgb(245, 247, 255),
                muted: Color32::from_rgb(154, 162, 198),
                muted_dim: Color32::from_rgb(104, 112, 148),
                accent: Color32::from_rgb(99, 102, 241),
                accent_hover: Color32::from_rgb(129, 140, 248),
                accent_fg: Color32::WHITE,
                accent_surface: Color32::from_rgb(28, 30, 68),
                success: Color32::from_rgb(52, 211, 153),
                warning: Color32::from_rgb(251, 191, 36),
                bad_red: Color32::from_rgb(248, 113, 113),
                is_light: false,
            },
            AppTheme::Matcha => Self {
                bg: Color32::from_rgb(10, 16, 14),
                topbar: Color32::from_rgb(15, 24, 20),
                surface: Color32::from_rgb(18, 28, 24),
                surface_2: Color32::from_rgb(25, 40, 34),
                surface_3: Color32::from_rgb(35, 56, 48),
                border: Color32::from_rgb(32, 50, 43),
                border_strong: Color32::from_rgb(56, 86, 74),
                text: Color32::from_rgb(241, 249, 245),
                muted: Color32::from_rgb(146, 174, 162),
                muted_dim: Color32::from_rgb(98, 126, 115),
                accent: Color32::from_rgb(16, 185, 129),
                accent_hover: Color32::from_rgb(52, 211, 153),
                accent_fg: Color32::from_rgb(8, 16, 12),
                accent_surface: Color32::from_rgb(16, 44, 34),
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                bad_red: Color32::from_rgb(248, 113, 113),
                is_light: false,
            },
            AppTheme::Amber => Self {
                bg: Color32::from_rgb(16, 13, 10),
                topbar: Color32::from_rgb(23, 19, 15),
                surface: Color32::from_rgb(28, 23, 18),
                surface_2: Color32::from_rgb(39, 32, 25),
                surface_3: Color32::from_rgb(54, 44, 34),
                border: Color32::from_rgb(48, 40, 31),
                border_strong: Color32::from_rgb(84, 69, 53),
                text: Color32::from_rgb(252, 248, 242),
                muted: Color32::from_rgb(180, 166, 149),
                muted_dim: Color32::from_rgb(128, 115, 100),
                accent: Color32::from_rgb(245, 158, 11),
                accent_hover: Color32::from_rgb(251, 191, 36),
                accent_fg: Color32::from_rgb(18, 13, 8),
                accent_surface: Color32::from_rgb(52, 38, 16),
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                bad_red: Color32::from_rgb(248, 113, 113),
                is_light: false,
            },
        }
    }

    /// Translucent overlay border for badges floating over artwork.
    pub fn overlay_hairline(self) -> Color32 {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
    }
}

pub fn blend_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
        (a.a() as f32 * inv + b.a() as f32 * t).round() as u8,
    )
}

pub fn palette(ctx: &egui::Context) -> Palette {
    ctx.data(|d| d.get_temp::<Palette>(egui::Id::new("aniplayer_palette")))
        .unwrap_or_else(|| Palette::for_theme(AppTheme::Wallfor))
}

pub fn apply_theme(ctx: &egui::Context, theme: AppTheme) {
    let p = Palette::for_theme(theme);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("aniplayer_palette"), p));
    let mut visuals = if p.is_light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.dark_mode = !p.is_light;
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.extreme_bg_color = p.bg;
    visuals.faint_bg_color = p.surface;
    visuals.code_bg_color = p.surface_2;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, p.border);
    visuals.window_corner_radius = egui::CornerRadius::same(4);
    visuals.override_text_color = None;

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = p.surface_2;
    visuals.widgets.inactive.weak_bg_fill = p.surface_2;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = p.surface_3;
    visuals.widgets.hovered.weak_bg_fill = p.surface_3;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.active.bg_fill = p.surface_3;
    visuals.widgets.active.weak_bg_fill = p.surface_3;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(4);

    visuals.widgets.open.bg_fill = p.surface_2;
    visuals.widgets.open.weak_bg_fill = p.surface_2;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(4);

    visuals.selection.bg_fill = p.accent_surface;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, p.accent);

    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.button_padding = egui::Vec2::new(11.0_f32, 6.0_f32);
    style.spacing.item_spacing = egui::Vec2::new(8.0_f32, 8.0_f32);
    style.spacing.interact_size.y = 30.0_f32;
    style.spacing.combo_height = 280.0_f32;
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    ctx.set_style(style);
}
