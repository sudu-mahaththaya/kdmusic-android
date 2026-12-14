package com.kdmusic.ytmusic

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** KD Music palette — desktop vibe (kdmusic `src/theme.rs` defaults:
 *  plum-charcoal glass surfaces, muted text) + KD brand accents
 *  (royal blue primary, pink for Queen/active states, sky for sync). */
object KdColors {
    val Bg = Color(0xFF0C0A0E)
    val Card = Color(0xFF1C1820)
    val CardLight = Color(0xFF26222A)
    val Blue = Color(0xFF2563EB)
    val Sky = Color(0xFF38BDF8)
    val Pink = Color(0xFFFF5C8A)
    val Text = Color(0xFFF2F0F5)
    val Dim = Color(0xFFB2ACBA)
    val Faint = Color(0xFF827C8C)
    val Divider = Color(0xFF342E3D)
}

private val KdScheme = darkColorScheme(
    primary = KdColors.Blue,
    onPrimary = Color.White,
    secondary = KdColors.Sky,
    tertiary = KdColors.Pink,
    background = KdColors.Bg,
    onBackground = KdColors.Text,
    surface = KdColors.Card,
    onSurface = KdColors.Text,
    surfaceVariant = KdColors.CardLight,
    onSurfaceVariant = KdColors.Dim,
    outline = KdColors.Divider,
)

@Composable
fun KdMusicTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = KdScheme, content = content)
}
