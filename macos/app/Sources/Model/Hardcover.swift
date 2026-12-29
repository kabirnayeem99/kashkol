import AppKit
import Observation
import Security

/// Reading status on hardcover.app. While it is switched off, or in a build
/// without a client id, nothing here runs: no request, no thread, no keychain.
@MainActor @Observable
final class HardcoverModel {
    static let available = hardcoverAvailable()

    private(set) var isOn = available && !DebugLibrary.isDebug && UserDefaults.standard.bool(forKey: "hardcover")
    private(set) var status: HardcoverStatus?
    private(set) var unclear: [HardcoverUnclear] = []
    private(set) var isSigningIn = false
    /// The access ran out or was taken back
    private(set) var signInAgain = false
    var problem: String?
    @ObservationIgnored private var link: HardcoverService?
    @ObservationIgnored private var core: LibraryCore?

    /// Another library: what is switched on holds for it too
    func use(_ core: LibraryCore) {
        self.core = core
        link = nil
        status = nil
        unclear = []
        // Switched on holds for this library from now on, unless it did already
        if isOn { setOn(true) }
    }

    private func connected() -> HardcoverService? {
        if link == nil, let core { link = core.hardcover(keychain: HardcoverKeychainItem()) }
        return link
    }

    func setOn(_ on: Bool) {
        guard Self.available, !DebugLibrary.isDebug, let link = connected() else { return }
        isOn = on
        UserDefaults.standard.set(on, forKey: "hardcover")
        Task {
            do { try await offMain { try link.setOn(on: on) } } catch { problem = error.text }
            await look()
            send()
        }
    }

    /// From the library alone
    func look() async {
        guard isOn, let link = connected() else { return }
        guard let found = try? await offMain({ (try link.status(), try link.booksToChoose()) }) else { return }
        (status, unclear) = found
    }

    /// What changed goes in the background, and nothing waits for it
    func send() {
        guard isOn, let link = connected() else { return }
        Task {
            let sent = try? await Task.detached(priority: .background) { try link.send() }.value
            if let sent { signInAgain = sent.signInAgain }
            await look()
        }
    }

    func signIn() {
        guard isOn, !isSigningIn, let link = connected() else { return }
        isSigningIn = true
        problem = nil
        Task {
            do {
                // It waits for the browser, on a thread of its own
                try await offMain { try link.signIn(browser: DefaultBrowser()) }
                signInAgain = false
            } catch { problem = error.text }
            isSigningIn = false
            await look()
            send()
        }
    }

    func cancelSignIn() {
        link?.cancelSignIn()
    }

    func signOut() {
        guard let link = connected() else { return }
        Task {
            try? await offMain { link.signOut() }
            signInAgain = false
            await look()
        }
    }

    func choose(_ book: Int64, _ found: Int64?) {
        change { try $0.choose(bookId: book, book: found) }
    }

    func leaveOut(_ book: Int64) {
        change { try $0.leaveOut(bookId: book) }
    }

    func sendFinishedToo() {
        change { try $0.sendFinishedToo() }
    }

    private func change(_ work: @escaping @Sendable (HardcoverService) throws -> Void) {
        guard let link = connected() else { return }
        Task {
            do { try await offMain { try work(link) } } catch { problem = error.text }
            await look()
            send()
        }
    }
}

private final class DefaultBrowser: HardcoverBrowser {
    func show(url: String) {
        guard let url = URL(string: url), url.scheme == "https" else { return }
        DispatchQueue.main.async { NSWorkspace.shared.open(url) }
    }
}

/// The tokens, in the keychain and nowhere else
private final class HardcoverKeychainItem: HardcoverKeychain {
    private var query: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: "org.kashkol.hardcover", kSecAttrAccount: "tokens"]
    }

    func load() -> String? {
        var query = query
        query[kSecReturnData] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func save(secret: String) {
        let value = [kSecValueData: Data(secret.utf8)]
        if SecItemUpdate(query as CFDictionary, value as CFDictionary) == errSecItemNotFound {
            SecItemAdd(query.merging(value) { $1 } as CFDictionary, nil)
        }
    }

    func delete() {
        SecItemDelete(query as CFDictionary)
    }
}
