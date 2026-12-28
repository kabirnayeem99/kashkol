import SwiftUI

struct HardcoverSettings: View {
    @Environment(AppModel.self) private var model
    @State private var isChoosing = false
    @State private var asksAboutFinished = false

    private var hardcover: HardcoverModel { model.hardcover }

    var body: some View {
        Section {
            Toggle("Send reading status to Hardcover", isOn: Binding(get: { hardcover.isOn }, set: hardcover.setOn))
                .disabled(model.core == nil)
            if hardcover.isOn { account }
            if let problem = hardcover.problem { Text(problem).foregroundStyle(.red) }
        } header: {
            Text("Hardcover")
        } footer: {
            Text("While this is on, hardcover.app is told which books you read, how far you are and when you finished them, and is asked for them by ISBN, or title and author. While it is off, nothing is sent.")
                .foregroundStyle(.secondary)
        }
        .task { await hardcover.look() }
        .sheet(isPresented: $isChoosing) { HardcoverChoices() }
    }

    @ViewBuilder private var account: some View {
        if hardcover.isSigningIn {
            LabeledContent("Waiting for your browser") {
                Button("Cancel", action: hardcover.cancelSignIn)
            }
        } else if hardcover.status?.signedIn == true && !hardcover.signInAgain {
            LabeledContent("Signed in") {
                Button("Sign Out", action: hardcover.signOut)
            }
        } else {
            LabeledContent(hardcover.signInAgain ? "Sign in again" : "Not signed in") {
                Button("Sign In…", action: hardcover.signIn)
            }
        }
        if !hardcover.unclear.isEmpty {
            LabeledContent("Books not found for certain: \(hardcover.unclear.count)") {
                Button("Choose…") { isChoosing = true }
            }
        }
        if let count = hardcover.status?.finishedBefore, count > 0 {
            Button("Send Finished Books Too…") { asksAboutFinished = true }
                .confirmationDialog("Send the books finished before to Hardcover as Read? There are \(count).", isPresented: $asksAboutFinished) {
                    Button("Send Them", action: hardcover.sendFinishedToo)
                }
        }
    }
}

/// Without covers, so that nothing is loaded from anywhere
private struct HardcoverChoices: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            List(model.hardcover.unclear, id: \.bookId) { book in
                VStack(alignment: .leading, spacing: 6) {
                    Text(book.title).font(.headline)
                    Text(book.authors.joined(separator: ", ")).foregroundStyle(.secondary)
                    ForEach(book.candidates, id: \.book) { found in
                        HStack {
                            Button("This One") { model.hardcover.choose(book.bookId, found.book) }
                            Text(verbatim: ([found.title, found.authors.joined(separator: ", "), found.year.map { String($0) }].compactMap(\.self).filter { !$0.isEmpty }).joined(separator: " · "))
                        }
                    }
                    HStack {
                        Button("None of These") { model.hardcover.choose(book.bookId, nil) }
                        Button("Leave This Book Out") { model.hardcover.leaveOut(book.bookId) }
                    }
                }
                .padding(.vertical, 6)
            }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
            .padding()
        }
        .frame(width: 520, height: 420)
    }
}
