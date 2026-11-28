// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import android.bluetooth.BluetoothClass
import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BatteryTest {
    @Test
    fun belowTwentyPercentShowsOnlyThen() {
        assertFalse(batteryShown(0, 5))
        assertTrue(batteryShown(1, 19))
        assertFalse(batteryShown(1, 20))
        assertTrue(batteryShown(2, 100))
    }

    @Test
    fun amberBelowTwentyAndRedBelowTen() {
        assertEquals(Color.White, batteryColor(20))
        val amber = batteryColor(19)
        assertNotEquals(Color.White, amber)
        assertEquals(amber, batteryColor(10))
        assertNotEquals(amber, batteryColor(9))
    }

    @Test
    fun headphonesSpeakersAndCarsByTheirClass() {
        assertEquals(BluetoothKind.Headphones, bluetoothKind(BluetoothClass.Device.AUDIO_VIDEO_HEADPHONES))
        assertEquals(BluetoothKind.Headphones, bluetoothKind(BluetoothClass.Device.AUDIO_VIDEO_WEARABLE_HEADSET))
        assertEquals(BluetoothKind.Speaker, bluetoothKind(BluetoothClass.Device.AUDIO_VIDEO_LOUDSPEAKER))
        assertEquals(BluetoothKind.Speaker, bluetoothKind(BluetoothClass.Device.AUDIO_VIDEO_PORTABLE_AUDIO))
        assertEquals(BluetoothKind.Car, bluetoothKind(BluetoothClass.Device.AUDIO_VIDEO_CAR_AUDIO))
        assertEquals(BluetoothKind.Headphones, bluetoothKind(null))
    }
}
