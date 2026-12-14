package com.kdmusic.ytmusic

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** KD Music palette — Trigon concept: light glass surfaces (off-white
 *  background, white raised cards), ink text, and the KD accents warmed
 *  for light backgrounds (deeper sky/pink so small text stays legible).
 *  The player hero adds the iridescent triangle-prism motif on top. */
object KdColors {
    val Bg = Color(0xFFF6F7FA)
    val Card = Color(0xFFFFFFFF)
    val CardLight = Color(0xFFEBEEF3)
    val Blue = Color(0xFF2563EB)
    // Accent text colors are AA-checked on the light surfaces (DESIGN.md):
    // Sky 5.5:1, Pink 4.9:1, Faint 4.8:1 on Bg.
    val Sky = Color(0xFF0369A1)
    val Pink = Color(0xFFCC1F6B)
    val Text = Color(0xFF171A21)
    val Dim = Color(0xFF5F6774)
    val Faint = Color(0xFF646E7E)
    val Divider = Color(0xFFE2E6EE)
}

private val KdScheme = lightColorScheme(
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
