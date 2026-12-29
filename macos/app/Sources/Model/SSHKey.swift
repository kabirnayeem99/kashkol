import SwiftUI

/// What is needed to reach KOReader over SSHKey, as it is in Settings
enum SSHKey {
    static let defaultPort: UInt16 = 2222
    static let defaultUser = "root"

    /// Kashkol's own key, and what it knows the e-reader by
    static let folder = (DebugLibrary.isDebug ? FileManager.default.temporaryDirectory : .applicationSupportDirectory)
        .appending(path: "Kashkol/ssh")
    static var ownKey: URL { folder.appending(path: "kashkol_ecdsa") }
    static var knownHosts: URL { folder.appending(path: "known_hosts") }

    /// Not in the library, as they can hold passwords
    static var backups: URL { folder.deletingLastPathComponent().appending(path: "KOReader Backups") }

    private static func text(_ key: String) -> String {
        (UserDefaults.standard.string(forKey: key) ?? "").trimmingCharacters(in: .whitespaces)
    }

    static var isSetUp: Bool { !text("sshHost").isEmpty }

    static var settings: SshSettings {
        let (user, key) = (text("sshUser"), text("sshKey"))
        return SshSettings(
            host: text("sshHost"), port: UInt16(text("sshPort")) ?? defaultPort, user: user.isEmpty ? defaultUser : user,
            key: key.isEmpty ? ownKey.path : key, knownHosts: knownHosts.path, folder: text("sshFolder"), backups: backups.path
        )
    }

    /// The e-reader that came by Wireless is most likely the one
    static func suggest(_ address: String) {
        guard !Preferences.isTest, !isSetUp else { return }
        UserDefaults.standard.set(address, forKey: "sshHost")
    }

    static func forget() throws {
        if FileManager.default.fileExists(atPath: knownHosts.path) { try FileManager.default.removeItem(at: knownHosts) }
    }
}

extension AppModel {
    func startSSH() async {
        guard let core, SSHKey.isSetUp else { return }
        let bridge = EReaderBridge(self)
        self.bridge = bridge
        let settings = SSHKey.settings
        do {
            try await offMain {
                if settings.key == SSHKey.ownKey.path { _ = try makeSshKey(path: settings.key) }
                core.startSsh(settings: settings, observer: bridge)
            }
            (Preferences.sshOn, Preferences.wirelessOn) = (true, false)
        } catch {
            show(error, "The connection could not be started")
        }
    }
}
