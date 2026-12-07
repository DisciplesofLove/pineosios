import SwiftUI
import UIKit
import UniformTypeIdentifiers
import UserNotifications

/// "Share to Joy" in any app's Share button: a link, some text or a page,
/// plus what you want Joy (or ATOM on your PC) to do with it. Joy picks it
/// up when it opens; a notification takes you straight there.
final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        Task { @MainActor in
            let shared = await Self.readShared(extensionContext)
            let host = UIHostingController(rootView: ShareSheet(shared: shared, done: { [weak self] in
                self?.extensionContext?.completeRequest(returningItems: nil)
            }))
            addChild(host)
            host.view.frame = view.bounds
            host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            host.view.backgroundColor = .clear
            view.addSubview(host.view)
            host.didMove(toParent: self)
        }
    }

    /// The link or text that was shared (the first one).
    static func readShared(_ ctx: NSExtensionContext?) async -> String {
        let providers = (ctx?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
        for p in providers where p.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
            if let u = try? await p.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL { return u.absoluteString }
        }
        for p in providers where p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
            if let t = try? await p.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String { return t }
        }
        let text = (ctx?.inputItems as? [NSExtensionItem])?.first?.attributedContentText?.string ?? ""
        return text
    }
}

struct ShareSheet: View {
    let shared: String
    let done: () -> Void
    @State private var ask = "Summarize this for me"
    @State private var sent = false

    var body: some View {
        VStack(spacing: 0) {
            Spacer()
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 10) {
                    Image(systemName: "sparkles").foregroundStyle(Color(red: 1, green: 0.76, blue: 0.29))
                    Text("Send to Joy").font(.headline)
                    Spacer()
                    Button("Cancel", action: done)
                }
                Text(shared.isEmpty ? "Nothing to share" : shared)
                    .font(.subheadline).foregroundStyle(.secondary).lineLimit(3)
                if sent {
                    Label("Joy has it. Tap the notification, or open Joy, to see the answer.", systemImage: "checkmark.circle.fill")
                        .foregroundStyle(Color(red: 0.18, green: 0.89, blue: 0.78))
                } else {
                    TextField("What should Joy do with it?", text: $ask, axis: .vertical)
                        .textFieldStyle(.roundedBorder).lineLimit(1...3)
                    HStack(spacing: 10) {
                        button("Ask Joy", filled: true) { send(ask) }
                        button("Give to ATOM on PC", filled: false) { send("Ask ATOM on my PC to: " + ask) }
                    }
                    HStack(spacing: 8) {
                        ForEach(["Summarize this for me", "Remind me about this tonight", "Save this to my notes"], id: \.self) { s in
                            Button(s) { ask = s }.font(.caption).buttonStyle(.bordered).lineLimit(1)
                        }
                    }
                }
            }
            .padding(20)
            .background(RoundedRectangle(cornerRadius: 24).fill(Color(.systemBackground)))
            .padding(10)
        }
        .background(Color.black.opacity(0.25).ignoresSafeArea())
    }

    func button(_ t: String, filled: Bool, _ a: @escaping () -> Void) -> some View {
        Button(action: a) {
            Text(t).font(.subheadline.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 11)
                .foregroundStyle(filled ? .white : .primary)
                .background(RoundedRectangle(cornerRadius: 12).fill(filled ? Color(red: 0.42, green: 0.35, blue: 0.88) : Color(.secondarySystemBackground)))
        }.disabled(shared.isEmpty)
    }

    func send(_ what: String) {
        let q = what.trimmingCharacters(in: .whitespacesAndNewlines) + ": " + shared
        JoyShared.request(.ask(q))
        let c = UNMutableNotificationContent()
        c.title = "Joy has your share"
        c.body = "Tap to see Joy's answer."
        c.userInfo = ["url": JoyShared.Action.open.url.absoluteString]
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "share-\(Date().timeIntervalSince1970)", content: c, trigger: UNTimeIntervalNotificationTrigger(timeInterval: 1, repeats: false)))
        sent = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.4, execute: done)
    }
}
