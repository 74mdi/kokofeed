package dev.pages.kokofeed

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.kokofeed_ffi.FfiException
import uniffi.kokofeed_ffi.Keystore

/**
 * Tokens and keys for the Rust core. An AES-GCM key lives in the Android Keystore and never
 * leaves it. Each value is encrypted with that key and the ciphertext sits in private preferences.
 * The entry name is bound in as associated data, so a ciphertext cannot be moved to another name.
 */
class AndroidSecrets(context: Context) : Keystore {
    private val prefs = context.getSharedPreferences("secrets", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        generator.init(
            KeyGenParameterSpec.Builder(
                ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    override fun get(key: String): ByteArray? {
        val stored = prefs.getString(key, null) ?: return null
        try {
            val raw = Base64.decode(stored, Base64.NO_WRAP)
            val iv = raw.copyOfRange(0, IV_BYTES)
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, iv))
            cipher.updateAAD(key.toByteArray())
            return cipher.doFinal(raw, IV_BYTES, raw.size - IV_BYTES)
        } catch (e: Exception) {
            throw FfiException.Failed("the saved secret for this account cannot be read: ${e.message}")
        }
    }

    override fun set(key: String, value: ByteArray) {
        try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.ENCRYPT_MODE, key())
            cipher.updateAAD(key.toByteArray())
            val sealed = cipher.iv + cipher.doFinal(value)
            val saved = prefs.edit().putString(key, Base64.encodeToString(sealed, Base64.NO_WRAP)).commit()
            if (!saved) throw FfiException.Failed("could not save the secret")
        } catch (e: FfiException) {
            throw e
        } catch (e: Exception) {
            throw FfiException.Failed("could not encrypt the secret: ${e.message}")
        }
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).commit()
    }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val ALIAS = "kokofeed-secrets"
        const val TRANSFORM = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
