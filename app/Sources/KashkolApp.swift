import SwiftUI

@main
struct KashkolApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    @State private var model = AppModel()

    var body: some Scene {
        Window("Kashkol", id: "main") {
            ContentView()
                .environment(model)
                .frame(minWidth: 860, minHeight: 500)
                .task {
                    delegate.model = model
                    await model.openLast()
                }
        }
        .defaultSize(width: 1240, height: 780)
        .commands {
            AppCommands(model: model)
            ReaderCommands()
        }

        WindowGroup(id: "reader", for: Int64.self) { $id in
            if let id { ReaderWindow(id: id).environment(model) }
        }
        .defaultSize(Preferences.readerWindowSize)
        .restorationBehavior(.disabled)

        Settings { SettingsView().environment(model) }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    @MainActor var model: AppModel?

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    @MainActor func applicationWillTerminate(_ notification: Notification) { model?.quit() }
}

struct AppCommands: Commands {
    let model: AppModel
    @FocusedValue(\.reader) private var reader

    private var books: [Book] {
        if let reader { reader.session.book.map { [$0] } ?? [] } else { model.selectedBooks }
    }

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("Add Books…") { choose(files: true) { model.add($0) } }
                .keyboardShortcut("o")
                .disabled(model.core == nil)
            Button("Import from calibre…") { chooseCalibre(model) }
                .disabled(model.core == nil || model.job != nil)
            Divider()
            Button("Choose Library Folder…") { chooseLibrary(model) }
            Button("Check Library Folder") { Task { await model.rescan() } }
                .keyboardShortcut("r")
                .disabled(model.core == nil)
        }
        CommandMenu("Book") { BookActions(model: model, books: books, isReading: reader != nil) }
    }
}

struct BookActions: View {
    let model: AppModel
    let books: [Book]
    var isReading = false

    private var ids: [Int64] { books.map(\.id) }

    var body: some View {
        Group {
            Button("Open") { books.prefix(5).forEach(model.openBook) }
                .keyboardShortcut(.downArrow)
                .disabled(isReading)
            Button("Open in Other App") { books.prefix(5).forEach(model.openInOtherApp) }
            Button("Show in Finder") { model.showInFinder(books) }
            Button("Edit Details…") { model.sheet = .edit(ids) }
                .keyboardShortcut("e")
                .disabled(isReading)
            Divider()
            Button("Send to KOReader") { model.send(ids) }
                .keyboardShortcut("d")
                .disabled(!model.deviceIsPresent)
            Menu("Reading Status") {
                ForEach(ReadingStatus.all, id: \.self) { status in
                    Button(status.title, systemImage: status.symbol) { model.setStatus(Set(ids), status) }
                }
            }
            Divider()
            Menu("Tools") { ToolButtons(model: model, books: books) }
                .disabled(isReading)
            Button("Undo Changes to Files") { model.restoreOriginals(books) }
                .disabled(isReading || !books.contains(where: \.hasOriginals))
            Divider()
            Button("Delete…", role: .destructive) { model.sheet = .delete(ids) }
                .keyboardShortcut(.delete)
                .disabled(isReading)
        }
        .disabled(books.isEmpty)
    }
}

@MainActor
func choose(files: Bool, message: String = "", then use: @escaping ([URL]) -> Void) {
    let panel = NSOpenPanel()
    panel.canChooseFiles = files
    panel.canChooseDirectories = true
    panel.canCreateDirectories = !files
    panel.allowsMultipleSelection = files
    panel.message = message
    if panel.runModal() == .OK { use(panel.urls) }
}

@MainActor
func chooseLibrary(_ model: AppModel) {
    choose(files: false, message: "Choose the folder for your books. A new, empty folder is best.") { urls in
        guard let url = urls.first else { return }
        let isLibrary = FileManager.default.fileExists(atPath: url.appending(path: ".library/library.db").path)
        let contents = (try? FileManager.default.contentsOfDirectory(at: url, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)) ?? []
        if !isLibrary, !contents.isEmpty {
            let question = NSAlert()
            question.messageText = "This folder is not empty"
            question.informativeText = "Books and documents directly in “\(url.lastPathComponent)” will become part of the library, and are renamed when you edit them. A new folder is safer."
            question.addButton(withTitle: "Cancel")
            question.addButton(withTitle: "Use This Folder")
            guard question.runModal() == .alertSecondButtonReturn else { return }
        }
        Task { await model.open(url) }
    }
}

@MainActor
func chooseCalibre(_ model: AppModel) {
    choose(files: false, message: "Choose your calibre library, the folder that has metadata.db in it. It is only read, never changed.") { urls in
        if let url = urls.first { model.importCalibre(url) }
    }
}
