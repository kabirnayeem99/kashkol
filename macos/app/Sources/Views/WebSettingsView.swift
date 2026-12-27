import CoreImage.CIFilterBuiltins
import SwiftUI
import SystemConfiguration

extension AppModel {
    /// A failure is shown in Settings, never as a window of its own
    func startWeb() async {
        guard let core else { return }
        let (port, user, password) = (Preferences.webPort, Preferences.webUser, Preferences.webPassword)
        do {
            let test = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
            try await offMain { try core.startWeb(port: port, user: user, password: password, onlyThisMac: test) }
            (webPort, webError) = (core.webState().port, nil)
        } catch {
            (webPort, webError) = (nil, error.text)
        }
    }

    /// Stops the server but remembers that it was on
    func closeWeb() async {
        guard let core else { return }
        try? await offMain { core.stopWeb() }
        (webPort, webError) = (nil, nil)
    }

    func switchWeb(_ on: Bool) async {
        if on {
            await startWeb()
            Preferences.webOn = webPort != nil
        } else {
            Preferences.webOn = false
            await closeWeb()
        }
    }

    func checkWeb() {
        guard webPort != nil, let state = core?.webState(), !state.running else { return }
        (webPort, webError) = (nil, state.error)
    }
}

/// The name other devices can find this Mac by, without looking anything up
func bonjourName() -> String? {
    (SCDynamicStoreCopyLocalHostName(nil) as String?).map { "\($0).local" }
}

func webAddresses(port: UInt16, ip: String?, name: String?) -> [String] {
    [ip, name].compactMap { $0 }.map { "http://\($0):\(port)" }
}

func qrCode(_ text: String) -> NSImage? {
    let filter = CIFilter.qrCodeGenerator()
    filter.message = Data(text.utf8)
    filter.correctionLevel = "M"
    // Scaled here, so that the squares stay sharp, with the quiet margin scanners need
    guard let code = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 8, y: 8)) else { return nil }
    let framed = code.composited(over: CIImage(color: .white).cropped(to: code.extent.insetBy(dx: -24, dy: -24)))
    guard let image = CIContext().createCGImage(framed, from: framed.extent) else { return nil }
    return NSImage(cgImage: image, size: NSSize(width: image.width, height: image.height))
}

struct WebSettingsSection: View {
    @Environment(AppModel.self) private var model
    @AppStorage("webPort") private var port = ""
    @AppStorage("webUser") private var user = ""
    @AppStorage("webPassword") private var password = ""
    @State private var busy = false

    private var isOn: Bool { model.webPort != nil }

    var body: some View {
        Section {
            Toggle("Read your library from a browser or phone", isOn: Binding(get: { isOn }, set: { on in
                busy = true
                Task {
                    await model.switchWeb(on)
                    busy = false
                }
            }))
            .disabled(busy || model.core == nil || (!isOn && password.isEmpty))
            Group {
                TextField("Port", text: $port, prompt: Text("8080"))
                TextField("User name", text: $user, prompt: Text("kashkol"))
                TextField("Password", text: $password, prompt: Text("Needed"))
            }
            .disabled(isOn)
            if password.isEmpty, !isOn {
                Text("Choose a password to switch it on.").foregroundStyle(.secondary)
            }
            if let error = model.webError {
                Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
            }
            if let port = model.webPort { addresses(port) }
        } header: {
            Text("Read in a Browser")
        } footer: {
            Text("For your home network only. The connection is not encrypted, so others on the network could see what is sent. Use a password you do not use anywhere else; it is stored as plain text. Nothing can be changed from a browser. Switch off to change the port, name or password.")
                .foregroundStyle(.secondary)
        }
        .task { model.checkWeb() }
    }

    @ViewBuilder private func addresses(_ port: UInt16) -> some View {
        let found = webAddresses(port: port, ip: localAddress(), name: bonjourName())
        if found.isEmpty {
            Text("Connect this Mac to a network to get an address.").foregroundStyle(.secondary)
        }
        ForEach(found, id: \.self) { address in
            row("In a browser", address)
            row("In a reading app (OPDS)", address + "/opds")
        }
        if let first = found.first, let code = qrCode(first) {
            LabeledContent("Scan with your phone") {
                Image(nsImage: code).interpolation(.none).resizable().frame(width: 140, height: 140)
                    .accessibilityLabel("QR code for \(first)")
            }
        }
    }

    private func row(_ title: String, _ address: String) -> some View {
        LabeledContent(title) {
            HStack {
                Text(address).textSelection(.enabled).lineLimit(1).truncationMode(.middle)
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(address, forType: .string)
                }
            }
        }
    }
}
