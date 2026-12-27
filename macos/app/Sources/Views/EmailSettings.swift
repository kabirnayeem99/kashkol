import SwiftUI

struct EmailSettings: View {
    @AppStorage("sendEmail") private var address = ""

    var body: some View {
        Section {
            TextField("Send to", text: $address, prompt: Text(verbatim: "name@kindle.com"))
        } header: {
            Text("Send by Email")
        } footer: {
            Text("The books are attached to a new message in your mail app, which you send yourself. For Send to Kindle, the address you send from has to be on Amazon’s approved list.")
                .foregroundStyle(.secondary)
        }
    }
}
