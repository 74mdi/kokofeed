import Foundation
import Security

/// Tokens and keys for the Rust core, kept in the iOS Keychain. Items are available after the
/// first unlock and never leave this device (no iCloud sync, no backup restore to another phone).
final class KeychainSecrets: Keystore, @unchecked Sendable {
    private let service = "dev.pages.kokofeed"

    private func query(_ key: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
    }

    private func failure(_ what: String, _ status: OSStatus) -> FfiError {
        FfiError.Failed(reason: "the keychain could not \(what) (status \(status))")
    }

    func get(key: String) throws -> Data? {
        var request = query(key)
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else { throw failure("read a secret", status) }
        return data
    }

    func set(key: String, value: Data) throws {
        SecItemDelete(query(key) as CFDictionary)
        var item = query(key)
        item[kSecValueData as String] = value
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else { throw failure("save a secret", status) }
    }

    func remove(key: String) throws {
        let status = SecItemDelete(query(key) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw failure("remove a secret", status) }
    }
}
