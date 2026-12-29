import XCTest
@testable import Kashkol

/// The rules about book files, which are Rust's, as the app sees them
final class BookFileTests: XCTestCase {
    private func book(_ names: [String]) -> [BookFile] {
        names.enumerated().map { index, name in
            BookFile(id: Int64(index), name: name, path: "/\(name)", format: bookFileName(name: name).format,
                     size: 1, missing: false, hasOriginal: false)
        }
    }

    func testWhichFileOpens() {
        let formats = Array(readerFormats)
        XCTAssertEqual(bestBookFile(files: book(["a.azw3", "a.pdf"]), accepted: formats), 1)
        XCTAssertEqual(bestBookFile(files: book(["a.pdf", "a.kepub.epub", "a.epub"]), accepted: formats), 2)
        XCTAssertEqual(bestBookFile(files: book(["a.kepub.epub"]), accepted: formats), 0)
        XCTAssertNil(bestBookFile(files: book(["a.azw3"]), accepted: formats))
    }

    func testKepubNameAndWording() {
        XCTAssertEqual(bookFileName(name: "A.kepub.epub").stem, "A")
        XCTAssertEqual(bookFileName(name: "A.kepub.epub").format, "kepub")
        XCTAssertEqual(seriesNumberText(number: 0), "0")
        XCTAssertEqual(shownPercent(progress: 99.6), 99)
    }

    func testSizesFromTheFolderListing() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder.appending(path: "inner"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        var expected: [String: Int64] = [:]
        // More than one call of the listing gives
        for number in 0..<2000 {
            let name = "بڑی کتاب کا نام \(number).epub"
            try Data(repeating: 1, count: number % 7).write(to: folder.appending(path: name))
            expected[name] = Int64(number % 7)
        }
        XCTAssertEqual(ListedSizes.read(folder), expected)
    }
}
