import XCTest
@testable import Kashkol

final class SavedSortTests: XCTestCase {
    /// Every word the settings of an installed app may hold for the sort order
    func testEverySavedSortIsStillRead() {
        let saved: [String: SortBy] = [
            "Title": .title, "Author": .author, "Series": .series, "Date Added": .added, "Published": .pubdate,
            "Rating": .rating, "Last Read": .lastRead, "Progress": .progress, "Pages": .pages,
        ]
        for (word, field) in saved {
            XCTAssertEqual(SortBy(savedWord: word), field, word)
            XCTAssertEqual(field.savedWord, word)
        }
        XCTAssertEqual(SortBy.all.count, saved.count)
    }
}
