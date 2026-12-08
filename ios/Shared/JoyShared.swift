import Foundation

/// What the Joy app and its widgets share, through the app group folder.
enum JoyShared {
    static let group = "group.io.joymarketplace.joy"
    static var folder: URL {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
            ?? FileManager.default.temporaryDirectory
    }
    static var snapshotURL: URL { folder.appendingPathComponent("snapshot.json") }
    static var avatarURL: URL { folder.appendingPathComponent("avatar.png") }
    static var defaults: UserDefaults { UserDefaults(suiteName: group) ?? .standard }

    /// A small picture of the day for the widgets. Counts and the glance lines
    /// only: no message words or notification titles.
    struct Snapshot: Codable, Equatable {
        var avatar = "atom"
        var mood = ""            // "cheer", "cold", ""
        var weather = ""         // the weather chip, e.g. "34° Snow"
        var calendar = ""        // next event chip
        var news = 0             // notifications waiting in Joy
        var atomBusy = 0         // ATOM jobs running on the PC
        var atomTitle = ""       // the running job's request, shortened
        var updated = Date()

        static func load() -> Snapshot {
            guard let d = try? Data(contentsOf: JoyShared.snapshotURL),
                  let s = try? JSONDecoder().decode(Snapshot.self, from: d) else { return Snapshot() }
            return s
        }
        func save() { if let d = try? JSONEncoder().encode(self) { try? d.write(to: JoyShared.snapshotURL, options: .atomic) } }
    }

    /// Something a widget, Siri or a Control Center button asked the app to do.
    enum Action: Equatable {
        case talk, ask(String), morning, focus(Int), open

        var url: URL {
            switch self {
            case .talk: return URL(string: "joy://talk")!
            case .morning: return URL(string: "joy://morning")!
            case .open: return URL(string: "joy://open")!
            case .focus(let m): return URL(string: "joy://focus?minutes=\(m)")!
            case .ask(let t):
                var c = URLComponents(string: "joy://ask")!
                c.queryItems = [URLQueryItem(name: "q", value: t)]
                return c.url!
            }
        }

        init?(url: URL) {
            guard url.scheme == "joy" else { return nil }
            let q = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
            switch url.host ?? "" {
            case "talk": self = .talk
            case "morning": self = .morning
            case "open": self = .open
            case "focus": self = .focus(Int(q.first { $0.name == "minutes" }?.value ?? "") ?? 25)
            case "ask":
                guard let t = q.first(where: { $0.name == "q" })?.value, !t.isEmpty else { return nil }
                self = .ask(t)
            default: return nil
            }
        }
    }

    /// Set by the app at launch: ask Joy without the screen (Siri).
    /// Answers what Joy said, and whether the app must be opened to finish.
    static var answer: ((String) async -> (String, Bool))?

    /// Hand an action to the app (it picks it up when it comes to the screen).
    static func request(_ a: Action) {
        defaults.set(a.url.absoluteString, forKey: "pending")
        NotificationCenter.default.post(name: .joyAction, object: nil)
    }

    static func takePending() -> Action? {
        guard let s = defaults.string(forKey: "pending"), let u = URL(string: s) else { return nil }
        defaults.removeObject(forKey: "pending")
        return Action(url: u)
    }
}

extension Notification.Name { static let joyAction = Notification.Name("joy.action") }
