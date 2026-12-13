package com.kdmusic.ytmusic

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** KD Music brand palette (sudu-mahaththaya.github.io/kdmusic/site):
 *  deep navy background, card navy, royal blue primary, pink accent. */
object KdColors {
    val Bg = Color(0xFF0B1220)
    val Card = Color(0xFF121C33)
    val CardLight = Color(0xFF1E2B4D)
    val Blue = Color(0xFF2563EB)
    val Sky = Color(0xFF38BDF8)
    val Pink = Color(0xFFFF5C8A)
    val Text = Color(0xFFEEF2FF)
    val Dim = Color(0xFFA8B3CF)
    val Divider = Color(0xFF24345C)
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
