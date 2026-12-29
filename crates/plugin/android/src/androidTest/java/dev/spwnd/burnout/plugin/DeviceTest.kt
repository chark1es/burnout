package dev.spwnd.burnout.plugin

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceTest {
    @Test
    fun silentRemindersUseTheirOwnChannel() {
        val normal = RestReceiver.reminderChannel(true)
        val quiet = RestReceiver.reminderChannel(false)
        assertEquals("rest", normal.id)
        assertTrue(quiet.id != normal.id)
        assertNull(quiet.sound)
    }

    @Test
    fun removeOnlyCameraFilesAndSkipNewCapturesDuringStartup() {
        val cache = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir
        val dir = Files.createTempDirectory(cache.toPath(), "photos").toFile()
        try {
            val old = File(dir, "JPEG_20261001_123456_123456789.jpg").apply { createNewFile() }
            val fresh = File.createTempFile("JPEG_20261001_123457_", ".jpg", dir)
            val other = File(dir, "JPEG_holiday.jpg").apply { createNewFile() }
            val folder = File(dir, "JPEG_20261001_123456_321.jpg").apply { mkdir() }
            Captures.remove(dir, "../${dir.name}/${old.name}")
            assertTrue(old.exists())
            check(old.setLastModified(fresh.lastModified() - 60000))
            Captures.sweep(dir, fresh.lastModified())
            assertFalse(old.exists())
            assertTrue(fresh.exists())
            Captures.remove(dir, fresh.name)
            assertFalse(fresh.exists())
            assertTrue(other.exists())
            assertTrue(folder.isDirectory)
        } finally { dir.deleteRecursively() }
    }
}
