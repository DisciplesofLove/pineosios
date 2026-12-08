import BackgroundTasks
import UIKit
import UserNotifications

/// New Joy chat and Team Channels messages: a banner when Joy isn't on
/// screen, and the unread count on the app icon. The peer-to-peer network
/// only runs while iOS lets the app run, so besides watching while the app
/// is open it also: keeps going for a short while after the app is left
/// (so what was just sent goes out), and checks again whenever iOS grants a
/// background refresh. Alerts while the app is fully closed need a push
/// from JoyCreate, which isn't built yet.
enum JoyAlerts {
    static let refreshID = "io.joymarketplace.joy.refresh"
    private static var timer: Timer?
    private static var grace: UIBackgroundTaskIdentifier = .invalid

    /// Call from the app's init (background tasks must be registered at launch).
    static func start() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: refreshID, using: nil) { task in
            schedule()
            // Give the network a moment to reach people, then look.
            let work = DispatchWorkItem { check(); task.setTaskCompleted(success: true) }
            task.expirationHandler = { work.cancel(); task.setTaskCompleted(success: false) }
            Pine.worker.asyncAfter(deadline: .now() + 18, execute: work)
        }
        DispatchQueue.main.async {
            timer = Timer.scheduledTimer(withTimeInterval: 12, repeats: true) { _ in Pine.worker.async { check() } }
            let nc = NotificationCenter.default
            nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
                schedule()
                // Up to about 25 s more, so a message just sent leaves the phone.
                if grace == .invalid {
                    grace = UIApplication.shared.beginBackgroundTask(withName: "joy-send") { endGrace() }
                    DispatchQueue.main.asyncAfter(deadline: .now() + 25) { endGrace() }
                }
            }
            nc.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
                endGrace()
                Pine.worker.async { check() }
            }
        }
    }

    private static func endGrace() {
        guard grace != .invalid else { return }
        Pine.worker.async { check() }
        UIApplication.shared.endBackgroundTask(grace)
        grace = .invalid
    }

    private static func schedule() {
        let r = BGAppRefreshTaskRequest(identifier: refreshID)
        r.earliestBeginDate = Date().addingTimeInterval(15 * 60)
        try? BGTaskScheduler.shared.submit(r)
    }

    /// Newest message already alerted, per conversation (ms).
    private static var told: [String: Double] {
        get { UserDefaults.standard.dictionary(forKey: "alerts.told") as? [String: Double] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: "alerts.told") }
    }

    /// Runs on the worker queue.
    static func check() {
        guard let st = PhoneSync.call("messages", "status", [:]) else { return }
        let news = st["news"] as? [[String: Any]] ?? []
        let unread = news.reduce(0) { $0 + ($1["unread"] as? Int ?? 0) }
        var was = told
        let first = UserDefaults.standard.object(forKey: "alerts.told") == nil
        var fresh: [[String: Any]] = []
        for n in news {
            guard let id = n["id"] as? String, let at = n["at"] as? Double else { continue }
            if at > (was[id] ?? 0) {
                was[id] = at
                fresh.append(n)
            }
        }
        told = was
        DispatchQueue.main.async {
            let center = UNUserNotificationCenter.current()
            center.setBadgeCount(unread) { _ in }
            // What was already there at first launch isn't news; neither is
            // anything while Joy is on screen.
            guard !first, !fresh.isEmpty, UIApplication.shared.applicationState != .active else { return }
            if !UserDefaults.standard.bool(forKey: "alerts.asked") {
                UserDefaults.standard.set(true, forKey: "alerts.asked")
                center.requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
            }
            for n in fresh.prefix(4) {
                let c = UNMutableNotificationContent()
                c.title = n["title"] as? String ?? "Joy"
                c.body = JoyOutside.short(n["last"] as? String ?? "New message", 160)
                c.sound = .default
                c.threadIdentifier = n["id"] as? String ?? "joy"
                c.userInfo = ["url": "joy://messages"]
                center.add(UNNotificationRequest(identifier: "msg-" + (n["id"] as? String ?? UUID().uuidString), content: c, trigger: nil))
            }
        }
    }

    /// Asks once, the first time there is a conversation to be told about.
    static func askOnce() {
        guard !UserDefaults.standard.bool(forKey: "alerts.asked") else { return }
        UserDefaults.standard.set(true, forKey: "alerts.asked")
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
    }
}
