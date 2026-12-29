import SwiftUI

struct AboutView: View {
    private static let width: CGFloat = 340
    private static let headerHeight: CGFloat = 236
    private static let bowlHeight: CGFloat = 112
    private static let nameHeight: CGFloat = 58
    /// Below the buttons of the window
    private static let headerTop: CGFloat = 30
    private static let gap: CGFloat = 12
    private static let lineGap: CGFloat = 4
    private static let margin: CGFloat = 20

    var body: some View {
        VStack(spacing: Self.gap) {
            header
            VStack(spacing: Self.lineGap) {
                Text("Kashkol").font(.title.bold())
                Text(AboutKashkol.version(of: Bundle.main.infoDictionary))
                    .font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                Text("An e-book reader for every book worth keeping").font(.callout)
            }
            AboutRows().padding(.horizontal, Self.margin)
        }
        .padding(.bottom, Self.margin)
        .frame(width: Self.width)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    /// The logo, laid out as the cover of a book
    private var header: some View {
        VStack(spacing: Self.lineGap) {
            if let bowl = NSImage(named: "bowl") {
                Image(nsImage: bowl).resizable().scaledToFit().frame(height: Self.bowlHeight).accessibilityHidden(true)
            }
            // The paper is blue in both appearances, so the ink on it is always the light one
            WrittenName(write: true, height: Self.nameHeight).environment(\.colorScheme, .dark)
        }
        .padding(.top, Self.headerTop)
        .frame(maxWidth: .infinity)
        .frame(height: Self.headerHeight, alignment: .top)
        .background(TornPaper())
    }

    private static var window: NSWindow?

    @MainActor static func makeWindow() -> NSWindow {
        let host = NSHostingController(rootView: AboutView())
        // The paper goes up behind the title bar
        host.safeAreaRegions = []
        let window = NSWindow(contentViewController: host)
        window.styleMask = [.titled, .closable, .fullSizeContentView]
        window.title = "About Kashkol"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isMovableByWindowBackground = true
        window.isReleasedWhenClosed = false
        return window
    }

    /// A new window each time it was closed, so that the name is written again
    @MainActor static func show() {
        if window?.isVisible != true {
            window = makeWindow()
            window?.center()
        }
        window?.makeKeyAndOrderFront(nil)
    }
}

/// Who made the app, and where its source, licence and thanks are
private struct AboutRows: View {
    private static let corner: CGFloat = 10
    private static let shade = 0.5

    var body: some View {
        VStack(spacing: 0) {
            AboutRow(symbol: "person") {
                HStack(spacing: 0) {
                    Text("Developed by ")
                    NameLink(name: "Naimul Kabir", destination: AboutKashkol.developerSite)
                }
            } sign: {
                EmptyView()
            }
            Divider()
            AboutLink(symbol: "chevron.left.forwardslash.chevron.right", title: "Source code", destination: AboutKashkol.source)
            Divider()
            AboutLink(symbol: "doc.text", title: "Free software under the GNU Affero General Public License v3",
                      destination: AboutKashkol.licence)
            Divider()
            AboutLink(symbol: "heart", title: "Acknowledgements", destination: AboutKashkol.acknowledgements)
        }
        .font(.callout)
        .background(.quaternary.opacity(Self.shade), in: .rect(cornerRadius: Self.corner))
        .clipShape(.rect(cornerRadius: Self.corner))
    }
}

private enum RowSize {
    static let symbolWidth: CGFloat = 22
    static let gap: CGFloat = 8
    static let side: CGFloat = 12
    static let above: CGFloat = 8
}

/// A symbol, and what stands beside it
private struct AboutRow<Content: View, Sign: View>: View {
    let symbol: String
    @ViewBuilder let content: Content
    /// At the right end
    @ViewBuilder let sign: Sign

    var body: some View {
        HStack(spacing: RowSize.gap) {
            Image(systemName: symbol).foregroundStyle(.secondary).frame(width: RowSize.symbolWidth).accessibilityHidden(true)
            content
            Spacer(minLength: 0)
            sign
        }
        .padding(.horizontal, RowSize.side).padding(.vertical, RowSize.above)
    }
}

/// A row that leads to a page as a whole
private struct AboutLink: View {
    let symbol: String
    let title: String
    let destination: URL

    @State private var isUnderPointer = false

    var body: some View {
        Link(destination: destination) {
            AboutRow(symbol: symbol) {
                Text(title).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
            } sign: {
                Image(systemName: "arrow.up.forward").font(.caption)
                    .foregroundStyle(isUnderPointer ? .secondary : .tertiary).accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .foregroundStyle(.primary)
        .background(isUnderPointer ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
        .onHover { isUnderPointer = $0 }
        .pointerStyle(.link)
        .help(destination.absoluteString)
    }
}

/// A person's name that opens their page
private struct NameLink: View {
    let name: String
    let destination: URL

    @State private var isUnderPointer = false

    var body: some View {
        Link(destination: destination) { Text(name).fontWeight(.medium).underline(isUnderPointer) }
            .foregroundStyle(.link)
            .onHover { isUnderPointer = $0 }
            .pointerStyle(.link)
            .help("Open the developer's website")
            .accessibilityHint("Opens the developer's website")
    }
}
