// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
import android.view.KeyEvent.KEYCODE_BUTTON_L1
import android.view.KeyEvent.KEYCODE_BUTTON_L2
import android.view.KeyEvent.KEYCODE_BUTTON_R1
import android.view.KeyEvent.KEYCODE_BUTTON_R2
import android.view.KeyEvent.KEYCODE_BUTTON_START
import android.view.KeyEvent.KEYCODE_DPAD_RIGHT
import android.view.KeyEvent.KEYCODE_MENU
import android.view.KeyEvent.KEYCODE_SEARCH
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusEventModifierNode
import androidx.compose.ui.focus.FocusProperties
import androidx.compose.ui.focus.FocusPropertiesModifierNode
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.FocusRequesterModifierNode
import androidx.compose.ui.focus.FocusState
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.focus.requestFocus
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.KeyInputModifierNode
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DelegatingNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.dp
import androidx.core.content.getSystemService
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Whether the app runs on a TV (Android TV, Google TV, Fire TV), which has a remote instead of a touchscreen. */
fun Context.isTv(): Boolean = getSystemService<UiModeManager>()?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION

/** Whether the screens are the TV's ([isTv]): dark, for the remote, opening with the player. */
val LocalTv = staticCompositionLocalOf { false }

/**
 * The colour of the frame around what has the remote's focus; only a TV has one ([InfrasonicTheme] sets it), since on a
 * touchscreen nothing shows the focus.
 */
val LocalFocusFrame = staticCompositionLocalOf<Color?> { null }

/** The edges a TV may cut off (overscan), which the TV's screens keep clear of. */
val TvSafeHorizontal = 48.dp
val TvSafeVertical = 27.dp

private val FRAME = 3.dp
private val FRAME_CORNER = 10.dp

private fun DrawScope.drawFocusFrame(color: Color) {
    val w = FRAME.toPx()
    drawRoundRect(color, Offset(w / 2, w / 2), Size(size.width - w, size.height - w), CornerRadius(FRAME_CORNER.toPx()), style = Stroke(w))
}

/**
 * How clickable things look on a TV: [ripple] (Material's, which [InfrasonicTheme] makes show the focus strongly) and a
 * frame in [color] while they have the focus, to be seen from the sofa. Material's own components use their ripple only.
 */
class TvFocusIndication(private val color: Color, private val ripple: IndicationNodeFactory) : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = FocusFrameIndication(interactionSource, color, ripple)

    override fun equals(other: Any?) = other is TvFocusIndication && other.color == color && other.ripple == ripple

    override fun hashCode() = 31 * color.hashCode() + ripple.hashCode()
}

private class FocusFrameIndication(private val source: InteractionSource, private val color: Color, ripple: IndicationNodeFactory) :
    DelegatingNode(), DrawModifierNode {
    private var focused = false

    init {
        delegate(ripple.create(source))
    }

    override fun onAttach() {
        coroutineScope.launch {
            source.interactions.collect {
                when (it) {
                    is FocusInteraction.Focus -> focused = true
                    is FocusInteraction.Unfocus -> focused = false
                    else -> return@collect
                }
                invalidateDraw()
            }
        }
    }

    override fun ContentDrawScope.draw() {
        drawContent()
        if (focused) drawFocusFrame(color)
    }
}

/**
 * The focus frame of [LocalFocusFrame] around this while it or something in it has the focus, for what is focusable but
 * not clickable (a slider, a knob); nothing where there is no frame colour (not a TV).
 */
fun Modifier.focusFrame(): Modifier = this then FocusFrameElement

private data object FocusFrameElement : ModifierNodeElement<FocusFrameNode>() {
    override fun create() = FocusFrameNode()

    override fun update(node: FocusFrameNode) {}
}

private class FocusFrameNode : Modifier.Node(), FocusEventModifierNode, DrawModifierNode, CompositionLocalConsumerModifierNode {
    private var focused = false

    override fun onFocusEvent(focusState: FocusState) {
        if (focused == focusState.hasFocus) return
        focused = focusState.hasFocus
        invalidateDraw()
    }

    override fun ContentDrawScope.draw() {
        drawContent()
        val color = currentValueOf(LocalFocusFrame)
        if (focused && color != null) drawFocusFrame(color)
    }
}

/**
 * The buttons inside a clickable row (★ and ⊘ beside a preset, ✕ and the handle in the queue) for a remote. Compose's
 * arrows move from row to row but never into one, so ▶ on the row goes to its first button, and ◀ from its first
 * button back to the row instead of on to the rail.
 */
fun Modifier.buttonsInside(): Modifier = this then ButtonsInsideElement

private data object ButtonsInsideElement : ModifierNodeElement<ButtonsInsideNode>() {
    override fun create() = ButtonsInsideNode()

    override fun update(node: ButtonsInsideNode) {}
}

private class ButtonsInsideNode :
    Modifier.Node(),
    FocusEventModifierNode,
    FocusPropertiesModifierNode,
    FocusRequesterModifierNode,
    KeyInputModifierNode,
    CompositionLocalConsumerModifierNode {
    /** The row itself has the focus, not one of its buttons. */
    private var focused = false

    override fun onFocusEvent(focusState: FocusState) {
        focused = focusState.isFocused
    }

    // Compose asks the row only when the focus leaves one of its buttons for somewhere outside the row.
    override fun applyFocusProperties(focusProperties: FocusProperties) {
        focusProperties.onExit = { if (requestedFocusDirection == FocusDirection.Left) requestFocus() }
    }

    override fun onKeyEvent(event: KeyEvent): Boolean {
        if (!focused || event.type != KeyEventType.KeyDown || event.nativeKeyEvent.keyCode != KEYCODE_DPAD_RIGHT) return false
        return currentValueOf(LocalFocusManager).moveFocus(FocusDirection.Enter)
    }

    override fun onPreKeyEvent(event: KeyEvent) = false
}

/**
 * The level that a remote's ◀ ▶ step a slider or knob from: the one it shows, or the one the last key set until it shows
 * that. A slow TV can handle the next press (or a held key's repeat) before the next frame, which would otherwise step
 * from the old level again.
 */
class KeyLevel(private var shown: Float) {
    var level = shown

    /** The control shows [value] now: that is where the next key starts, unless it is the level shown before. */
    fun show(value: Float) {
        if (value == shown) return
        shown = value
        level = value
    }
}

/** The [KeyLevel] of a control that shows [value]. */
@Composable
fun rememberKeyLevel(value: Float): KeyLevel = remember { KeyLevel(value) }.apply { show(value) }

/** How often [KeepFocus] looks for something to focus while nothing has the focus (a page still loading, say). */
private const val KEEP_FOCUS_MS = 100L

/** How many times [KeepFocus] looks: for 3 s in its target, then for 3 s in all of it, then the remote's next key decides. */
private const val KEEP_FOCUS_TRIES = 30

/**
 * Keeps the remote's focus in [content]: whenever nothing in it has the focus (it just opened, or what had the focus went
 * away, like a row that was removed or a tile that opened another page), the focus goes to the first element of
 * [target], as soon as there is one; [target] is all of [content] unless given (the page beside the TV's rail, say).
 * A target without anything to focus (an empty page) leaves the focus to the rest of [content].
 */
@Composable
fun KeepFocus(modifier: Modifier = Modifier, target: FocusRequester? = null, content: @Composable () -> Unit) {
    val own = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    Box(modifier.onFocusChanged { focused = it.hasFocus }.focusRequester(own).focusGroup()) { content() }
    LaunchedEffect(focused) {
        repeat(2 * KEEP_FOCUS_TRIES) { i ->
            if (focused) return@LaunchedEffect
            delay(KEEP_FOCUS_MS)
            // A group passes the focus on to its first focusable element.
            (if (target != null && i < KEEP_FOCUS_TRIES) target else own).requestFocus()
        }
    }
}

/**
 * On a TV, moves the remote's focus to the first element of [target] when this opens, as soon as there is one, rather
 * than where [KeepFocus] puts it, the first element of the page: a page that starts with a menu of its own (Settings'
 * groups) opens with the focus in its content (UX-focus).
 */
@Composable
fun FocusWhenOpened(target: FocusRequester) {
    if (!LocalTv.current) return
    LaunchedEffect(Unit) {
        repeat(KEEP_FOCUS_TRIES) {
            if (target.requestFocus()) return@LaunchedEffect
            delay(KEEP_FOCUS_MS)
        }
    }
}

/**
 * The remote's menu key (☰) on this, or on what has the focus in it, does what a long press does on a touchscreen:
 * [action] when the key is let go.
 */
fun Modifier.onMenuKey(action: () -> Unit): Modifier = onKeyEvent {
    if (it.nativeKeyEvent.keyCode != KEYCODE_MENU) return@onKeyEvent false
    if (it.type == KeyEventType.KeyUp) action()
    true
}

/** What a game controller's buttons (and a remote's search key) do anywhere in the app. A and B are OK and Back by Android already. */
enum class ControllerKey { Previous, Next, Rewind, Forward, PlayPause, Search }

/** L1 and R1 the previous and next song, L2 and R2 back and forward in the song, Start ⏯; null for other keys. */
fun controllerKey(keyCode: Int): ControllerKey? = when (keyCode) {
    KEYCODE_BUTTON_L1 -> ControllerKey.Previous
    KEYCODE_BUTTON_R1 -> ControllerKey.Next
    KEYCODE_BUTTON_L2 -> ControllerKey.Rewind
    KEYCODE_BUTTON_R2 -> ControllerKey.Forward
    KEYCODE_BUTTON_START -> ControllerKey.PlayPause
    KEYCODE_SEARCH -> ControllerKey.Search
    else -> null
}

/** Seconds that L2 and R2 move in the song, each press (held, they keep going). */
const val CONTROLLER_SEEK_SECONDS = 10.0
