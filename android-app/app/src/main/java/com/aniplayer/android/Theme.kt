package com.aniplayer.android

import android.content.Context
import androidx.compose.ui.graphics.Color

enum class AppTheme(val id: String, val label: String) {
    Wallfor("wallfor", "Wallfor Dark"),
    Linear("linear", "Linear Dark"),
    Raycast("raycast", "Raycast Command"),
    Spotify("spotify", "Spotify Cinema"),
    Cinema("cinema", "Кино"),
    Graphite("graphite", "Графит"),
    Oled("oled", "OLED Чёрный"),
    Cyber("cyber", "Неон"),
    Matcha("matcha", "Матча"),
    Amber("amber", "Янтарь"),
    WallforContrast("wallfor_contrast", "Wallfor Контраст"),
    WallforLight("wallfor_light", "Wallfor Светлая");

    companion object {
        fun fromId(id: String?): AppTheme = entries.find { it.id == id } ?: Wallfor
    }
}

data class Palette(
    val bg: Color,
    val surface: Color,
    val surface2: Color,
    val surface3: Color,
    val border: Color,
    val borderStrong: Color,
    val text: Color,
    val muted: Color,
    val mutedDim: Color,
    val accent: Color,
    val accentFg: Color,
    val success: Color,
    val warning: Color,
    val badRed: Color,
    val isLight: Boolean = false,
) {
    companion object {
        fun forTheme(theme: AppTheme): Palette = when (theme) {
            AppTheme.Linear -> Palette(
                bg = Color(0xFF08090A), surface = Color(0xFF0F1011), surface2 = Color(0xFF17181B),
                surface3 = Color(0xFF212328), border = Color(0xFF222429), borderStrong = Color(0xFF343740),
                text = Color(0xFFF7F8F8), muted = Color(0xFFD0D6E0), mutedDim = Color(0xFF8A8F98),
                accent = Color(0xFF5E6AD2), accentFg = Color.White,
                success = Color(0xFF27A644), warning = Color(0xFFF0BF00), badRed = Color(0xFFE5484D),
            )
            AppTheme.Raycast -> Palette(
                bg = Color(0xFF07080A), surface = Color(0xFF101113), surface2 = Color(0xFF18191D),
                surface3 = Color(0xFF222429), border = Color(0xFF23252A), borderStrong = Color(0xFF34373F),
                text = Color(0xFFFFFFFF), muted = Color(0xFFC2C4C9), mutedDim = Color(0xFF82858D),
                accent = Color(0xFFFF6161), accentFg = Color.White,
                success = Color(0xFF59D499), warning = Color(0xFFFFC531), badRed = Color(0xFFFF6363),
            )
            AppTheme.Spotify -> Palette(
                bg = Color(0xFF0A0A0A), surface = Color(0xFF121212), surface2 = Color(0xFF1C1C1C),
                surface3 = Color(0xFF282828), border = Color(0xFF262626), borderStrong = Color(0xFF3B3B3B),
                text = Color(0xFFFFFFFF), muted = Color(0xFFB3B3B3), mutedDim = Color(0xFF7A7A7A),
                accent = Color(0xFF1ED760), accentFg = Color(0xFF080A08),
                success = Color(0xFF1ED760), warning = Color(0xFFFFA42B), badRed = Color(0xFFF3727F),
            )
            AppTheme.Wallfor -> Palette(
                bg = Color(0xFF0E1014), surface = Color(0xFF16181D), surface2 = Color(0xFF1E2128),
                surface3 = Color(0xFF272B35), border = Color(0xFF262A33), borderStrong = Color(0xFF383E4B),
                text = Color(0xFFECEFF4), muted = Color(0xFF9EA6B5), mutedDim = Color(0xFF6B7382),
                accent = Color(0xFF4C8BF5), accentFg = Color.White,
                success = Color(0xFF30A46C), warning = Color(0xFFE5A00D), badRed = Color(0xFFE5484D),
            )
            AppTheme.WallforContrast -> Palette(
                bg = Color(0xFF07080B), surface = Color(0xFF101218), surface2 = Color(0xFF181C24),
                surface3 = Color(0xFF232834), border = Color(0xFF2B3140), borderStrong = Color(0xFF434C61),
                text = Color(0xFFFFFFFF), muted = Color(0xFFB5BECE), mutedDim = Color(0xFF7B8598),
                accent = Color(0xFF38BDF8), accentFg = Color(0xFF061018),
                success = Color(0xFF34D399), warning = Color(0xFFFBBF24), badRed = Color(0xFFF87171),
            )
            AppTheme.WallforLight -> Palette(
                bg = Color(0xFFF4F6FA), surface = Color(0xFFFFFFFF), surface2 = Color(0xFFEDF0F6),
                surface3 = Color(0xFFE1E6F0), border = Color(0xFFD7DDE8), borderStrong = Color(0xFFB8C1D1),
                text = Color(0xFF141821), muted = Color(0xFF4C5566), mutedDim = Color(0xFF798294),
                accent = Color(0xFF2563EB), accentFg = Color.White,
                success = Color(0xFF16A34A), warning = Color(0xFFD97706), badRed = Color(0xFFDC2626),
                isLight = true,
            )
            AppTheme.Cinema -> Palette(
                bg = Color(0xFF0B0D12), surface = Color(0xFF131620), surface2 = Color(0xFF1B1F2D),
                surface3 = Color(0xFF252A3C), border = Color(0xFF252A3A), borderStrong = Color(0xFF394158),
                text = Color(0xFFF0F2F7), muted = Color(0xFF98A0B2), mutedDim = Color(0xFF676F82),
                accent = Color(0xFFE5484D), accentFg = Color.White,
                success = Color(0xFF30A46C), warning = Color(0xFFE5A00D), badRed = Color(0xFFE5484D),
            )
            AppTheme.Graphite -> Palette(
                bg = Color(0xFF111214), surface = Color(0xFF191B1E), surface2 = Color(0xFF22252A),
                surface3 = Color(0xFF2C3037), border = Color(0xFF2C3037), borderStrong = Color(0xFF424751),
                text = Color(0xFFEDEDEF), muted = Color(0xFF9E9FA5), mutedDim = Color(0xFF6E7076),
                accent = Color(0xFFD4D7DD), accentFg = Color(0xFF111214),
                success = Color(0xFF4ADE80), warning = Color(0xFFFACC15), badRed = Color(0xFFF87171),
            )
            AppTheme.Oled -> Palette(
                bg = Color(0xFF000000), surface = Color(0xFF0A0B0E), surface2 = Color(0xFF13151B),
                surface3 = Color(0xFF1D2028), border = Color(0xFF1F232C), borderStrong = Color(0xFF323846),
                text = Color(0xFFF5F7FA), muted = Color(0xFF9AA2B1), mutedDim = Color(0xFF68707E),
                accent = Color(0xFFE5484D), accentFg = Color.White,
                success = Color(0xFF30A46C), warning = Color(0xFFE5A00D), badRed = Color(0xFFE5484D),
            )
            AppTheme.Cyber -> Palette(
                bg = Color(0xFF090A12), surface = Color(0xFF111322), surface2 = Color(0xFF191D33),
                surface3 = Color(0xFF232845), border = Color(0xFF252A47), borderStrong = Color(0xFF3A426E),
                text = Color(0xFFF0F2FF), muted = Color(0xFF9CA4C4), mutedDim = Color(0xFF6A7294),
                accent = Color(0xFF7C6BFF), accentFg = Color.White,
                success = Color(0xFF2DD4BF), warning = Color(0xFFFBBF24), badRed = Color(0xFFFB7185),
            )
            AppTheme.Matcha -> Palette(
                bg = Color(0xFF0B100D), surface = Color(0xFF121A15), surface2 = Color(0xFF1A251E),
                surface3 = Color(0xFF24332A), border = Color(0xFF233229), borderStrong = Color(0xFF354B3E),
                text = Color(0xFFEDF5EF), muted = Color(0xFF96AE9E), mutedDim = Color(0xFF657D6D),
                accent = Color(0xFF34D399), accentFg = Color(0xFF07140E),
                success = Color(0xFF34D399), warning = Color(0xFFFBBF24), badRed = Color(0xFFF87171),
            )
            AppTheme.Amber -> Palette(
                bg = Color(0xFF100D09), surface = Color(0xFF19150F), surface2 = Color(0xFF241E16),
                surface3 = Color(0xFF31281E), border = Color(0xFF31291F), borderStrong = Color(0xFF4A3E2F),
                text = Color(0xFFF7F2EA), muted = Color(0xFFB5A896), mutedDim = Color(0xFF807464),
                accent = Color(0xFFF59E0B), accentFg = Color(0xFF120D05),
                success = Color(0xFF4ADE80), warning = Color(0xFFF59E0B), badRed = Color(0xFFF87171),
            )
        }
    }
}

const val DEFAULT_ENG_PROXY_URL = "https://anivexa-api-s4dt.onrender.com"

data class MobileSettings(
    val theme: AppTheme = AppTheme.Wallfor,
    val defaultMode: String = "ru_dub", // ru_dub, eng_dub, eng_sub
    val autoNext: Boolean = true,
    val autoSkipOpEd: Boolean = false,
    val preferAiSubtitles: Boolean = false,
    val whisperTranslateToEn: Boolean = false,
    val subFontSizeSp: Float = 18f,
    val subBgStyle: Int = 1, // 0 = none, 1 = dark box, 2 = outline/shadow
    val subOffsetMs: Long = 0L,
    val anilistToken: String = "",
    val shikimoriToken: String = "",
    val engProxyUrl: String = DEFAULT_ENG_PROXY_URL,
)

object SettingsStore {
    private const val PREFS = "aniplayer_mobile_settings"

    fun load(context: Context): MobileSettings {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return MobileSettings(
            theme = AppTheme.fromId(p.getString("theme", "wallfor")),
            defaultMode = p.getString("default_mode", "ru_dub") ?: "ru_dub",
            autoNext = p.getBoolean("auto_next", true),
            autoSkipOpEd = p.getBoolean("auto_skip_op_ed", false),
            preferAiSubtitles = p.getBoolean("prefer_ai_subtitles", false),
            whisperTranslateToEn = p.getBoolean("whisper_translate_to_en", false),
            subFontSizeSp = p.getFloat("sub_font_size", 18f).coerceIn(14f, 30f),
            subBgStyle = p.getInt("sub_bg_style", 1),
            subOffsetMs = p.getLong("sub_offset_ms", 0L),
            anilistToken = p.getString("anilist_token", "") ?: "",
            shikimoriToken = p.getString("shikimori_token", "") ?: "",
            engProxyUrl = if (p.contains("eng_proxy_url")) {
                p.getString("eng_proxy_url", "") ?: ""
            } else {
                DEFAULT_ENG_PROXY_URL
            },
        )
    }

    fun save(context: Context, s: MobileSettings) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("theme", s.theme.id)
            .putString("default_mode", s.defaultMode)
            .putBoolean("auto_next", s.autoNext)
            .putBoolean("auto_skip_op_ed", s.autoSkipOpEd)
            .putBoolean("prefer_ai_subtitles", s.preferAiSubtitles)
            .putBoolean("whisper_translate_to_en", s.whisperTranslateToEn)
            .putFloat("sub_font_size", s.subFontSizeSp)
            .putInt("sub_bg_style", s.subBgStyle)
            .putLong("sub_offset_ms", s.subOffsetMs)
            .putString("anilist_token", s.anilistToken)
            .putString("shikimori_token", s.shikimoriToken)
            .putString("eng_proxy_url", s.engProxyUrl)
            .apply()
    }
}
