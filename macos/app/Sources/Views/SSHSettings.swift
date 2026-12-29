import SwiftUI

struct SSHSettings: View {
    @Environment(AppModel.self) private var model
    @AppStorage("sshHost") private var host = ""
    @AppStorage("sshPort") private var port = ""
    @AppStorage("sshUser") private var user = ""
    @AppStorage("sshFolder") private var folder = ""
    @AppStorage("sshKey") private var key = ""
    @State private var publicKey: String?
    @State private var problem: String?
    @State private var knowsEReader = false

    var body: some View {
        Section {
            TextField("Address", text: $host, prompt: Text(verbatim: "192.168.1.50"))
            TextField("Port", text: $port, prompt: Text(verbatim: String(SSHKey.defaultPort)))
            TextField("User", text: $user, prompt: Text(verbatim: SSHKey.defaultUser))
            TextField("Books folder", text: $folder, prompt: Text("The one in KOReader’s settings"))
            LabeledContent("Key") {
                HStack {
                    Text(key.isEmpty ? "Kashkol’s own" : (key as NSString).abbreviatingWithTildeInPath).truncationMode(.middle).lineLimit(1)
                    if !key.isEmpty { Button("Use Kashkol’s Own") { key = "" } }
                    Button("Choose…", action: chooseKey)
                }
            }
            if key.isEmpty {
                if let publicKey {
                    Text("Add this line to settings/SSH/authorized_keys in the koreader folder of your e-reader:")
                    HStack {
                        // On one line, as a break would show a hyphen that is not in it
                        Text(publicKey).font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
                        Button("Copy") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(publicKey, forType: .string)
                        }
                    }
                } else {
                    Button("Make the Key", action: makeKey)
                }
            }
            if let problem { Text(problem).foregroundStyle(.red) }
            if knowsEReader {
                Button("Forget This E-reader") {
                    do { try SSHKey.forget() } catch { problem = error.text }
                    look()
                }
                .help("Accept another e-reader, or this one after KOReader was installed afresh")
            }
        } header: {
            Text("KOReader by SSH")
        } footer: {
            Text("Start the SSH server in KOReader under Network, then choose Connect beside KOReader in the sidebar. The key must have no passphrase. Your own SSH settings are neither used nor changed. Changes apply when you connect again.")
                .foregroundStyle(.secondary)
        }
        .onAppear(perform: look)
        .onChange(of: model.connection?.name) { look() }
    }

    private func look() {
        knowsEReader = FileManager.default.fileExists(atPath: SSHKey.knownHosts.path)
        if FileManager.default.fileExists(atPath: SSHKey.ownKey.path) { makeKey() }
    }

    private func makeKey() {
        do { (publicKey, problem) = (try makeSshKey(path: SSHKey.ownKey.path), nil) } catch { problem = error.text }
    }

    private func chooseKey() {
        let panel = NSOpenPanel()
        panel.showsHiddenFiles = true
        panel.directoryURL = .homeDirectory.appending(path: ".ssh")
        panel.message = "Choose the private key, the file without .pub."
        guard panel.runModal() == .OK, let url = panel.url else { return }
        key = (url.pathExtension == "pub" ? url.deletingPathExtension() : url).path
    }
}
