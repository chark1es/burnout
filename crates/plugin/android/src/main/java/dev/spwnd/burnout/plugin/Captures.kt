package dev.spwnd.burnout.plugin

import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption

// RustWebChromeClient.createImageFile uses a localised yyyyMMdd_HHmmss
// timestamp followed by File.createTempFile's decimal suffix.
internal object Captures {
    private val capture = Regex("""JPEG_\p{Nd}{8}_\p{Nd}{6}_[0-9]{1,20}\.jpg""")

    fun remove(pictures: File?, name: String) {
        if (pictures == null || !capture.matches(name)) return
        val path = File(pictures, name).toPath()
        if (Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) Files.deleteIfExists(path)
    }

    fun sweep(pictures: File?, before: Long = Long.MAX_VALUE) {
        pictures?.listFiles()?.forEach { file ->
            if (file.lastModified() < before) remove(pictures, file.name)
        }
    }
}
