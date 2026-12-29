import XCTest
@testable import Kashkol

final class DescriptionTests: XCTestCase {
    private func plain(_ html: String) -> String { String(formattedDescription(html).characters) }

    private func parts(_ html: String, _ style: InlinePresentationIntent) -> [String] {
        let text = formattedDescription(html)
        return text.runs.filter { $0.inlinePresentationIntent?.contains(style) == true }.map { String(text[$0.range].characters) }
    }

    func testParagraphsAndBreaks() {
        XCTAssertEqual(plain("<div>\n<p>One\n line</p><p></p>\n<p>Two<br/>three</p></div>"), "One line\n\nTwo\nthree")
        XCTAssertEqual(plain("<h3>Title</h3>Text<hr>End"), "Title\n\nText\n\nEnd")
    }

    func testStyles() {
        let html = "<p>A <b>bold <i>both</i></b> and <EM class=\"x\">slanted</EM>.</p>"
        XCTAssertEqual(plain(html), "A bold both and slanted.")
        XCTAssertEqual(parts(html, .stronglyEmphasized), ["bold", "both"])
        XCTAssertEqual(parts(html, .emphasized), ["both", "slanted"])
        XCTAssertEqual(parts("<h2>Head</h2>text", .stronglyEmphasized), ["Head"])
    }

    func testLists() {
        XCTAssertEqual(plain("<p>x</p><ul><li>a</li><li>b</li></ul><ol><li>c</li><li>d</li></ol><p>y</p>"),
                       "x\n\n•  a\n•  b\n\n1. c\n2. d\n\ny")
    }

    func testOtherTagsAndEntities() {
        XCTAssertEqual(plain("<span style='a'>Tom</span> &amp; <a href=\"http://x\">J&eacute;r&#244;me</a> &#8212; &#x2019; &foo;<!-- <b>no</b> --><style>p{}</style>"),
                       "Tom & Jérôme — ’ &foo;")
        XCTAssertEqual(plain("<p>Le&oacute;n &amp; Garc&iacute;a</p>"), "León & García")
    }

    func testPlainTextStaysAsItIs() {
        XCTAssertEqual(plain("One\n\nTwo, 1 < 2"), "One\n\nTwo, 1 < 2")
        XCTAssertEqual(plain("One &amp;\n\nTwo"), "One &\n\nTwo")
        XCTAssertEqual(plain("<p>cut off <b"), "cut off")
        XCTAssertEqual(plain(""), "")
    }
}
