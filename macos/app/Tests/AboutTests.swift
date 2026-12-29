import SwiftUI
import XCTest
@testable import Kashkol

/// What the About window says. With PICTURES set, also saves what it looks like.
@MainActor
final class AboutTests: XCTestCase {
    /// Until the name is written, in milliseconds
    private static let written = 2300

    func testVersion() {
        let info: [String: Any] = ["CFBundleShortVersionString": "1.2.3", "CFBundleVersion": "45"]
        XCTAssertEqual(AboutKashkol.version(of: info), "Version 1.2.3 (45)")
        XCTAssertEqual(AboutKashkol.version(of: nil), "Version ? (?)")
    }

    func testPages() {
        XCTAssertEqual(AboutKashkol.licence.absoluteString, AboutKashkol.source.absoluteString + "/blob/main/LICENSE")
        XCTAssertEqual(AboutKashkol.acknowledgements.absoluteString, AboutKashkol.source.absoluteString + "/blob/main/docs/acknowledgements.md")
    }

    func testTornEdge() {
        let sheet = CGRect(x: 0, y: 0, width: 340, height: 200)
        for waves in [TornEdge.over, TornEdge.under] {
            let edge = TornEdge(waves: waves)
            XCTAssertTrue(sheet.contains(edge.path(in: sheet).boundingRect), "the tear only takes paper away")
            XCTAssertNotEqual(edge.depth(at: 10), edge.depth(at: 60))
        }
    }

    func testPictures() async throws {
        guard let folder = ProcessInfo.processInfo.environment["PICTURES"] else { return }
        for (name, look) in [("about", NSAppearance.Name.aqua), ("about-dark", .darkAqua)] {
            let window = AboutView.makeWindow()
            window.appearance = NSAppearance(named: look)
            window.orderBack(nil)
            try await Task.sleep(for: .milliseconds(Self.written))
            let host = try XCTUnwrap(window.contentView)
            let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: bitmap)
            try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: folder).appending(path: "\(name).png"))
            window.close()
        }
    }
}
