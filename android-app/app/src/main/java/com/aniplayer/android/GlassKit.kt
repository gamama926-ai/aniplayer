package com.aniplayer.android

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import java.util.Calendar

/**
 * SoundCloud-Android inspired glassmorphism surface:
 * frosted translucent fill, top specular sheen, and subtle vertical gradient hairline border.
 */
fun Modifier.glassSurface(
    pal: Palette,
    shape: Shape = RoundedCornerShape(16.dp),
    alpha: Float = 0.78f,
    accentGlow: Boolean = false,
): Modifier {
    val fillColor = pal.surface.copy(alpha = if (pal.isLight) (alpha + 0.14f).coerceAtMost(0.96f) else alpha)
    val topBorder = if (accentGlow) {
        pal.accent.copy(alpha = 0.50f)
    } else if (pal.isLight) {
        Color.Black.copy(alpha = 0.10f)
    } else {
        Color.White.copy(alpha = 0.15f)
    }
    val bottomBorder = if (pal.isLight) {
        Color.Black.copy(alpha = 0.04f)
    } else {
        Color.White.copy(alpha = 0.03f)
    }
    val sheenTop = if (pal.isLight) Color.White.copy(alpha = 0.35f) else Color.White.copy(alpha = 0.07f)

    return this
        .clip(shape)
        .background(fillColor)
        .background(
            Brush.verticalGradient(
                0f to sheenTop,
                0.45f to Color.Transparent,
            )
        )
        .border(
            width = 1.dp,
            brush = Brush.verticalGradient(listOf(topBorder, bottomBorder)),
            shape = shape,
        )
}

/**
 * Tactile spring-like press scale micro-interaction (0.97f on press) inspired by SoundCloud-Android GlassKit.
 */
fun Modifier.pressScale(onClick: () -> Unit): Modifier = composed {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val scale by animateFloatAsState(
        targetValue = if (pressed) 0.965f else 1f,
        animationSpec = tween(durationMillis = 110),
        label = "pressScale",
    )
    this
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
        .clickable(
            interactionSource = interactionSource,
            indication = null,
            onClick = onClick,
        )
}

/**
 * Soft ambient radial aura behind the entire app canvas (adapts to active theme accent).
 */
@Composable
fun AmbientAuraBackground(pal: Palette, modifier: Modifier = Modifier) {
    val glowAlpha = if (pal.isLight) 0.10f else 0.16f
    val secondaryAlpha = if (pal.isLight) 0.05f else 0.09f
    Box(
        modifier = modifier
            .fillMaxSize()
            .background(pal.bg)
            .drawWithContent {
                drawContent()
                if (size.width <= 0f || size.height <= 0f) return@drawWithContent
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(pal.accent.copy(alpha = glowAlpha), Color.Transparent),
                        center = Offset(size.width * 0.18f, size.height * 0.06f),
                        radius = (size.width * 0.95f).coerceAtLeast(1f),
                    )
                )
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(pal.accent.copy(alpha = secondaryAlpha), Color.Transparent),
                        center = Offset(size.width * 0.88f, size.height * 0.52f),
                        radius = (size.width * 0.85f).coerceAtLeast(1f),
                    )
                )
            }
    )
}

fun timeOfDayGreeting(): String {
    val hour = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
    return when (hour) {
        in 5..11 -> "Доброе утро"
        in 12..17 -> "Добрый день"
        in 18..22 -> "Добрый вечер"
        else -> "Доброй ночи"
    }
}

/**
 * Floating frosted-glass bottom navigation capsule (SoundCloud-Android style).
 */
@Composable
fun FloatingGlassNavBar(
    pal: Palette,
    selectedTab: Int,
    searchOpen: Boolean,
    onSelectTab: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val pillShape = RoundedCornerShape(24.dp)
    val itemPill = RoundedCornerShape(18.dp)
    val tabs: List<Triple<Int, ImageVector, String>> = listOf(
        Triple(0, Icons.Default.Home, "Главная"),
        Triple(1, Icons.Default.Bookmark, "Библиотека"),
        Triple(2, Icons.Default.School, "Обучение"),
        Triple(3, Icons.Default.Settings, "Настройки"),
    )

    val config = androidx.compose.ui.platform.LocalConfiguration.current
    val outerHPad = if (config.screenWidthDp < 360) 8.dp else 14.dp

    Box(
        modifier = modifier.fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
    Row(
        modifier = Modifier
            .widthIn(max = 520.dp)
            .fillMaxWidth()
            .padding(horizontal = outerHPad)
            .glassSurface(pal, shape = pillShape, alpha = 0.95f)
            .padding(horizontal = 6.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        tabs.forEach { (idx, icon, label) ->
            val selected = selectedTab == idx && !searchOpen
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(itemPill)
                    .background(
                        if (selected) pal.accent.copy(alpha = 0.16f) else Color.Transparent
                    )
                    .then(
                        if (selected) {
                            Modifier.border(1.dp, pal.accent.copy(alpha = 0.35f), itemPill)
                        } else {
                            Modifier
                        }
                    )
                    .clickable { onSelectTab(idx) }
                    .padding(vertical = 7.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Icon(
                    icon,
                    contentDescription = label,
                    tint = if (selected) pal.accent else pal.muted,
                    modifier = Modifier.size(20.dp),
                )
                Text(
                    label,
                    color = if (selected) pal.text else pal.mutedDim,
                    fontSize = if (config.screenWidthDp < 360) 9.5.sp else 10.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
    }
}

/**
 * Floating "Continue Watching" mini-player bar above the glass navigation capsule,
 * inspired by SoundCloud-Android's floating track bar.
 */
@Composable
fun FloatingContinueMiniBar(
    pal: Palette,
    item: HistoryItem,
    onResume: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val barShape = RoundedCornerShape(18.dp)
    val frac = if (item.duration > 10.0) (item.time / item.duration).toFloat().coerceIn(0.02f, 1f) else 0.05f
    val remMin = if (item.duration > 10.0) ((item.duration - item.time).coerceAtLeast(0.0) / 60.0).toInt() else 0

    val config = androidx.compose.ui.platform.LocalConfiguration.current
    val outerHPad = if (config.screenWidthDp < 360) 8.dp else 14.dp

    Box(
        modifier = modifier.fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
    Box(
        modifier = Modifier
            .widthIn(max = 520.dp)
            .fillMaxWidth()
            .padding(horizontal = outerHPad)
            .pressScale(onClick = onResume)
            .glassSurface(pal, shape = barShape, alpha = 0.88f, accentGlow = true)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            AsyncImage(
                model = item.poster,
                contentDescription = item.title,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(pal.surface2),
            )
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(
                    item.title,
                    color = pal.text,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val sub = if (remMin > 0) "Серия ${item.episode} • осталось $remMin мин" else "Серия ${item.episode}"
                Text(sub, color = pal.muted, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(
                modifier = Modifier
                    .size(34.dp)
                    .clip(CircleShape)
                    .background(pal.accent),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Default.PlayArrow,
                    contentDescription = "Продолжить",
                    tint = pal.accentFg,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
        // Subtle progress bar along the bottom edge of the mini-bar
        Box(
            modifier = Modifier
                .align(Alignment.BottomStart)
                .fillMaxWidth()
                .height(2.5.dp)
                .background(pal.border)
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth(frac)
                    .fillMaxHeight()
                    .background(pal.accent)
            )
        }
    }
    }
}
