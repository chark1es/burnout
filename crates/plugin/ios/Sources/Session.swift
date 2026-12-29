import Foundation
import Security

enum Session {
    private static var query: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "dev.spwnd.burnout",
            kSecAttrAccount as String: "session",
            kSecAttrSynchronizable as String: false
        ]
    }

    private enum Failure: Error { case unavailable }

    static func read() throws -> String? {
        var request = query
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        if status == errSecDecode {
            try? write(nil)
            return nil
        }
        guard status == errSecSuccess else { throw Failure.unavailable }
        guard let data = result as? Data, let token = String(data: data, encoding: .utf8),
              !token.isEmpty else {
            try write(nil)
            return nil
        }
        return token
    }

    static func write(_ token: String?) throws {
        guard let token else {
            let status = SecItemDelete(query as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure.unavailable }
            return
        }
        let attributes: [String: Any] = [
            kSecValueData as String: Data(token.utf8),
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        ]
        var status = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            let record = query.merging(attributes) { _, new in new }
            status = SecItemAdd(record as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw Failure.unavailable }
    }
}
