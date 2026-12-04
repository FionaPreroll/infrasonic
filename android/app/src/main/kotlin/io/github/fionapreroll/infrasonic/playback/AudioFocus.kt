// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.playback

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import androidx.core.content.ContextCompat
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.logMessage

/**
 * Audio focus and "becoming noisy" for the Rust engine, which plays through AAudio and knows
 * nothing about either: pause for calls and other apps, resume after short interruptions,
 * pause when headphones are unplugged. Ducking is done by the system. Unless [yields] says so,
 * other apps do not pause the music: a TV's home screen takes the focus for live TV as soon as
 * the user leaves the app.
 */
class AudioFocus(private val context: Context, private val controller: PlayerController, private val yields: () -> Boolean) {
    private val am = context.getSystemService(AudioManager::class.java)
    private var hasFocus = false
    private var resumeOnGain = false
    private var noisyRegistered = false
    private var abandonLater = false

    private val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build(),
        )
        .setWillPauseWhenDucked(false)
        .setOnAudioFocusChangeListener { change ->
            when (change) {
                AudioManager.AUDIOFOCUS_GAIN -> {
                    hasFocus = true
                    if (resumeOnGain) controller.command(PlayerCommand.Play)
                    resumeOnGain = false
                }
                AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, AudioManager.AUDIOFOCUS_LOSS -> {
                    val transient = change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
                    logMessage("info", "another app took the audio focus${if (transient) " for a while" else ""}; pause: ${yields()}")
                    // Playing on, the app keeps the focus as far as it knows: it takes it back only when played again.
                    if (!yields()) return@setOnAudioFocusChangeListener
                    if (transient) {
                        resumeOnGain = controller.isPlaying
                    } else {
                        hasFocus = false
                        resumeOnGain = false
                        abandonLater = true
                    }
                    controller.command(PlayerCommand.Pause)
                }
            }
        }
        .build()

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(c: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) controller.command(PlayerCommand.Pause)
        }
    }

    private val onChange: () -> Unit = { update() }

    init {
        controller.addListener(onChange)
    }

    private fun update() {
        if (abandonLater) {
            abandonLater = false
            am.abandonAudioFocusRequest(request)
        }
        // While a TV plays, this device leaves the audio to other apps.
        if (controller.playsHere) {
            if (!hasFocus) {
                val r = am.requestAudioFocus(request)
                hasFocus = r == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
                if (r == AudioManager.AUDIOFOCUS_REQUEST_FAILED && yields()) controller.command(PlayerCommand.Pause)
            }
            if (!noisyRegistered) {
                ContextCompat.registerReceiver(
                    context, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED,
                )
                noisyRegistered = true
            }
        } else {
            if (noisyRegistered) {
                context.unregisterReceiver(noisy)
                noisyRegistered = false
            }
            // Keep the focus during a transient loss, so that playback resumes afterwards.
            if (hasFocus && !resumeOnGain) {
                am.abandonAudioFocusRequest(request)
                hasFocus = false
            }
        }
    }

    fun release() {
        controller.removeListener(onChange)
        if (noisyRegistered) context.unregisterReceiver(noisy)
        noisyRegistered = false
        if (hasFocus) am.abandonAudioFocusRequest(request)
        hasFocus = false
    }
}
