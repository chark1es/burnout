package dev.spwnd.burnout.plugin

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

// The private key never leaves Android Keystore. The authenticated ciphertext
// lives outside both the cloud and device-transfer backup domains.
internal object Session {
    private const val alias = "dev.spwnd.burnout.session"
    private const val algorithm = "AES/GCM/NoPadding"
    private const val ivSize = 12
    private fun file(context: Context) = AtomicFile(File(context.noBackupFilesDir, "session"))
    private fun store() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun generate(): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(KeyGenParameterSpec.Builder(alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256).build())
        return generator.generateKey()
    }

    @Synchronized
    fun read(context: Context): String? {
        val file = file(context)
        if (!file.baseFile.exists()) return null
        val bytes = file.readFully()
        try {
            if (bytes.size > ivSize + 16) {
                val key = store().getKey(alias, null) as? SecretKey
                if (key != null) {
                    val cipher = Cipher.getInstance(algorithm)
                    cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, ivSize))
                    return cipher.doFinal(bytes, ivSize, bytes.size - ivSize).decodeToString()
                }
            }
        } catch (_: GeneralSecurityException) {
            // A missing, invalidated or mismatched device key means signed out.
        }
        write(context, null)
        return null
    }

    @Synchronized
    fun write(context: Context, token: String?) {
        val file = file(context)
        if (token == null) {
            file.delete()
            store().apply { if (containsAlias(alias)) deleteEntry(alias) }
            check(!file.baseFile.exists())
            return
        }
        val key = store().getKey(alias, null) as? SecretKey ?: generate()
        val cipher = Cipher.getInstance(algorithm)
        cipher.init(Cipher.ENCRYPT_MODE, key)
        check(cipher.iv.size == ivSize)
        val encrypted = cipher.iv + cipher.doFinal(token.toByteArray())
        val output = file.startWrite()
        try {
            output.write(encrypted)
            file.finishWrite(output)
        } catch (error: Exception) {
            file.failWrite(output)
            throw error
        }
    }
}
