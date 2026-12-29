import CoreImage
import SwiftUI
import XCTest
@testable import Kashkol

/// The server for browsers, switched on and off as Settings does
@MainActor
final class WebTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private let environment = ProcessInfo.processInfo.environment
    private let keys = ["webOn", "webPort", "webUser", "webPassword"]

    override func setUp() async throws {
        keys.forEach(UserDefaults.standard.removeObject)
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-web-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        model = AppModel()
        // Debug builds open nothing else
        setenv("KASHKOL_LIBRARY", folder.path, 1)
        await model.open(folder, remember: false)
        XCTAssertNil(model.alert?.message)
    }

    override func tearDown() async throws {
        model.quit()
        keys.forEach(UserDefaults.standard.removeObject)
        try FileManager.default.removeItem(at: folder)
    }

    private func status(_ port: UInt16, password: String?) async throws -> Int {
        var request = URLRequest(url: try XCTUnwrap(URL(string: "http://127.0.0.1:\(port)/opds")))
        if let password {
            request.setValue("Basic " + Data("kashkol:\(password)".utf8).base64EncodedString(), forHTTPHeaderField: "Authorization")
        }
        let openBook = URLSession(configuration: .ephemeral)
        let (_, response) = try await openBook.data(for: request)
        return (response as? HTTPURLResponse)?.statusCode ?? 0
    }

    private func freePort() throws -> UInt16 {
        let core = try XCTUnwrap(model.core)
        try core.startWeb(port: 0, user: "kashkol", password: "x", onlyThisMac: true)
        defer { core.stopWeb() }
        return core.webState().port
    }

    func testSwitchingOnAndOff() async throws {
        await model.switchWeb(true)
        XCTAssertNil(model.webPort)
        XCTAssertEqual(model.webError, "Choose a password first.")
        XCTAssertFalse(Preferences.webOn)

        let port = try freePort()
        UserDefaults.standard.set(String(port), forKey: "webPort")
        UserDefaults.standard.set("open sesame", forKey: "webPassword")
        await model.switchWeb(true)
        XCTAssertNil(model.webError)
        XCTAssertEqual(model.webPort, port)
        XCTAssertTrue(Preferences.webOn)
        var answer = try await status(port, password: nil)
        XCTAssertEqual(answer, 401)
        answer = try await status(port, password: "open sesame")
        XCTAssertEqual(answer, 200)

        // Another library: the server moves over to it
        await model.open(folder, remember: false)
        XCTAssertEqual(model.webPort, port)
        answer = try await status(port, password: "open sesame")
        XCTAssertEqual(answer, 200)
        try await picture("web-settings-on")

        await model.switchWeb(false)
        XCTAssertNil(model.webPort)
        XCTAssertFalse(Preferences.webOn)
        do {
            _ = try await status(port, password: "open sesame")
            XCTFail("still answering")
        } catch {}
    }

    func testATakenPortIsSaidNotSwapped() async throws {
        let other = try LibraryCore.open(folder: folder.path)
        try other.startWeb(port: 0, user: "kashkol", password: "x", onlyThisMac: true)
        defer { other.stopWeb() }
        let port = other.webState().port
        UserDefaults.standard.set(String(port), forKey: "webPort")
        UserDefaults.standard.set("x", forKey: "webPassword")
        Preferences.webOn = true
        await model.startWeb()
        XCTAssertNil(model.webPort)
        XCTAssertNil(model.alert)
        XCTAssertEqual(model.webError, "Port \(port) is in use, perhaps by calibre. Choose another one.")
        XCTAssertTrue(Preferences.webOn, "tried again at the next start")
        try await picture("web-settings-taken")
    }

    func testTheCodeHoldsTheAddress() throws {
        XCTAssertEqual(webAddresses(port: 8080, ip: "192.168.1.5", name: "mac.local"), ["http://192.168.1.5:8080", "http://mac.local:8080"])
        let code = try XCTUnwrap(qrCode("http://192.168.1.5:8080"))
        let image = try XCTUnwrap(code.cgImage(forProposedRect: nil, context: nil, hints: nil))
        let detector = try XCTUnwrap(CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: nil))
        let found = detector.features(in: CIImage(cgImage: image)).compactMap { ($0 as? CIQRCodeFeature)?.messageString }
        XCTAssertEqual(found, ["http://192.168.1.5:8080"])
    }

    private func picture(_ name: String) async throws {
        guard let pictures = environment["PICTURES"] else { return }
        let view = Form { WebSettingsSection() }.formStyle(.grouped)
        let size = NSSize(width: 560, height: 640)
        let host = NSHostingView(rootView: view.environment(model).frame(width: size.width, height: size.height).background(Color(nsColor: .windowBackgroundColor)))
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.orderBack(nil)
        try await Task.sleep(for: .milliseconds(500))
        let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: bitmap)
        try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: pictures).appending(path: "\(name).png"))
        window.close()
    }
}
