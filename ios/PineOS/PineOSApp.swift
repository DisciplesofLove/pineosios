import SwiftUI
import UserNotifications

/// PineOS on iPhone: a regular app (iOS doesn't allow replacement home
/// screens) running the same Rust system service, Joy agent and Aurora shell
/// as the PinePhone. Hardware actions go through `IOSPlatform`.
@main
struct PineOSApp: App {
    init() {
        Pine.start()
        PhoneSync.start()
        JoyAlerts.start()
        JoyShared.answer = { text in
            await withCheckedContinuation { done in
                Pine.worker.async {
                    let out = Pine.take(text.withCString { pineos_ask($0) })
                    let j = (try? JSONSerialization.jsonObject(with: Data(out.utf8))) as? [String: Any] ?? [:]
                    done.resume(returning: (j["said"] as? String ?? "", j["open"] as? Bool ?? false))
                }
            }
        }
        UNUserNotificationCenter.current().delegate = JoyNotifications.shared
        // Testing: `simctl launch … -joyURL joy://morning` acts like a widget tap.
        let args = ProcessInfo.processInfo.arguments
        if let i = args.firstIndex(of: "-joyURL"), i + 1 < args.count,
           let u = URL(string: args[i + 1]), let a = JoyShared.Action(url: u) {
            JoyShared.request(a)
        }
    }

    var body: some Scene {
        WindowGroup {
            ShellView()
                .ignoresSafeArea()
                .background(Color(red: 6 / 255, green: 7 / 255, blue: 26 / 255))
                .preferredColorScheme(.dark)
                // joy://talk, joy://ask?q=…: from widgets and notifications.
                .onOpenURL { JoyOutside.open($0) }
        }
    }
}

/// Thin Swift wrapper over crates/pine-mobile/include/pineos.h.
enum Pine {
    /// One serial queue: PineOS calls stay in order and off the main thread.
    static let worker = DispatchQueue(label: "org.pineos.worker")

    /// PineOS's private folder (joy.json, home.json, chat …).
    static let runtimeDir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("pineos")

    static func start() {
        try? FileManager.default.createDirectory(at: runtimeDir, withIntermediateDirectories: true)
        var platform = IOSPlatform.cPlatform()
        _ = runtimeDir.path.withCString { pineos_start($0, &platform) }
        JoyPhotos.watch()
    }

    static func take(_ p: UnsafeMutablePointer<CChar>?) -> String {
        guard let p else { return "" }
        defer { pineos_free(p) }
        return String(cString: p)
    }

    static func page() -> String { take(pineos_ui_page()) }
    static func action(_ json: String) -> String { take(json.withCString { pineos_ui_action($0) }) }
}
