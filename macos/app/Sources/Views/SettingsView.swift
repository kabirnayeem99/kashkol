import SwiftUI

struct SettingsView: View {
    @Environment(AppModel.self) private var model
    @AppStorage("devicePort") private var port = ""
    @AppStorage("devicePassword") private var password = ""
    @AppStorage("k2pdfoptPath") private var k2pdfopt = ""
    @AppStorage("writeIntoEpubs") private var writeIntoEpubs = true

    var body: some View {
        Form {
            Section {
                LabeledContent("Folder") {
                    HStack {
                        Text(model.folder?.path ?? "None").textSelection(.enabled).truncationMode(.middle).lineLimit(1)
                        Button("Choose…") { chooseLibrary(model) }
                    }
                }
                Toggle("Write details into EPUB files", isOn: $writeIntoEpubs)
            } header: {
                Text("Library")
            } footer: {
                Text("When you change a book’s details or cover, or add a book, its EPUB is changed too, so that reading apps show them. The first original is kept, and Restore Original File brings it back.")
                    .foregroundStyle(.secondary)
            }
            Section {
                TextField("Port", text: $port, prompt: Text("9090"))
                TextField("Password", text: $password, prompt: Text("None"))
            } header: {
                Text("KOReader")
            } footer: {
                Text("The password has to be the same as in KOReader's calibre settings. It is stored as plain text, as it is in KOReader, so do not use one you need elsewhere. Changes apply when you switch Wireless on again.")
                    .foregroundStyle(.secondary)
            }
            SSHSettings()
            ShelfSettings()
            EmailSettings()
            WebSettingsSection()
            if HardcoverModel.available { HardcoverSettings() }
            Section("K2pdfopt") {
                LabeledContent("Program") {
                    HStack {
                        Text(k2pdfopt.isEmpty ? (installedK2pdfopt() ?? "Not installed") : k2pdfopt).truncationMode(.middle).lineLimit(1)
                        Button("Choose…") { choose(files: true) { k2pdfopt = $0.first?.path ?? "" } }
                    }
                }
            }
            Section {
                Text(mcpConfiguration).font(.callout.monospaced()).textSelection(.enabled)
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(mcpConfiguration, forType: .string)
                }
            } header: {
                Text("AI Agents")
            } footer: {
                Text("Add this to the MCP settings of your AI app. Agents can read your library and highlights, but only suggest changes. You decide about each one in AI Suggestions.")
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: 560, height: 620)
    }

    private var mcpConfiguration: String {
        let server: [String: Any] = [
            "command": Bundle.main.bundleURL.appending(path: "Contents/MacOS/kashkol-mcp").path,
            "args": [model.folder?.path ?? ""],
        ]
        let json = try? JSONSerialization.data(withJSONObject: ["mcpServers": ["kashkol": server]], options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        return json.map { String(decoding: $0, as: UTF8.self) } ?? ""
    }
}
