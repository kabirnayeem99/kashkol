import Foundation

/// What the About window says of the app, and the pages it leads to
enum AboutKashkol {
    static let developerSite = URL(string: "https://kabirnayeem99.github.io")!
    static let source = URL(string: "https://github.com/kabirnayeem99/kashkol")!
    static let licence = source.appending(path: "blob/main/LICENSE")
    static let acknowledgements = source.appending(path: "blob/main/docs/acknowledgements.md")

    /// The version as the window shows it, from the app's own Info.plist
    static func version(of info: [String: Any]?) -> String {
        let number = info?["CFBundleShortVersionString"] as? String ?? "?"
        let build = info?["CFBundleVersion"] as? String ?? "?"
        return "Version \(number) (\(build))"
    }
}
