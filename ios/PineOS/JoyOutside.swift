import ActivityKit
import AppIntents
import UIKit
import UserNotifications
import WebKit
import WidgetKit

/// Joy outside the app: keeps the widgets' picture of the day fresh, runs
/// what Siri, widgets and Control Center ask for, shows ATOM's jobs as a
/// Live Activity, and says when ATOM is done.
enum JoyOutside {
    weak static var web: WKWebView?
    private static var pageReady = false

    /// Runs after the page's own scripts: after each redraw of the home
    /// screen, send the app a small snapshot (and the character's picture
    /// when its outfit changes) for the widgets.
    static let script = """
    (function () {
      if (!window.pine || !pine.render) return;
      const orig = pine.render;
      let t = 0, lastAv = '';
      pine.render = function () { const r = orig.apply(this, arguments); clearTimeout(t); t = setTimeout(snap, 700); return r; };
      setTimeout(snap, 1500);
      function toPng(svg) {
        return new Promise(ok => {
          let s = svg.replace('<svg', '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="340"');
          s = s.replace(/(<svg[^>]*>)/, '$1<style>.pm-open{display:none}</style>');
          const img = new Image();
          img.onload = () => { const c = document.createElement('canvas'); c.width = 240; c.height = 340;
            c.getContext('2d').drawImage(img, 0, 0, 240, 340); ok(c.toDataURL('image/png')); };
          img.onerror = () => ok('');
          img.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(s);
        });
      }
      async function snap() {
        const home = document.getElementById('pm-home'); if (!home) return;
        let layout = {}; try { layout = JSON.parse(home.dataset.layout || '{}'); } catch (_) {}
        const glance = {};
        document.querySelectorAll('.p-glance .p-chip[data-open]').forEach(c => { glance[c.dataset.open] = c.textContent.trim(); });
        let news = 0; try { Object.values(JSON.parse(home.dataset.news || '{}')).forEach(n => { news += +n || 0; }); } catch (_) {}
        const av = layout.avatar || 'atom', key = av + JSON.stringify(layout.outfit || {});
        let png = '';
        if (key !== lastAv && window.pineAvatars) { png = await toPng(pineAvatars.svg(av, layout.outfit || {})); if (png) lastAv = key; }
        webkit.messageHandlers.native.postMessage(JSON.stringify({ do: 'snapshot', png, snap: {
          avatar: av, mood: document.querySelector('.pm-cold') ? 'cold' : '',
          weather: glance.weather || '', calendar: glance.calendar || '', news, atomBusy: +home.dataset.atom || 0 } }));
      }
    })();
    """

    // MARK: Snapshot for the widgets

    static func snapshot(_ c: [String: Any]) {
        let s = c["snap"] as? [String: Any] ?? [:]
        var snap = JoyShared.Snapshot()
        snap.avatar = s["avatar"] as? String ?? "atom"
        snap.mood = s["mood"] as? String ?? ""
        snap.weather = s["weather"] as? String ?? ""
        snap.calendar = s["calendar"] as? String ?? ""
        snap.news = s["news"] as? Int ?? 0
        snap.atomBusy = s["atomBusy"] as? Int ?? 0
        let jobs = Atom.jobs()
        snap.atomTitle = jobs.first { $0.active }.map { short($0.request) } ?? ""
        var changed = false
        if let png = c["png"] as? String, !png.isEmpty, let img = Native.picture(png), let data = img.pngData() {
            try? data.write(to: JoyShared.avatarURL, options: .atomic)
            changed = true
        }
        var old = JoyShared.Snapshot.load()
        old.updated = snap.updated
        if old != snap { snap.save(); changed = true }
        if changed { WidgetCenter.shared.reloadAllTimelines() }
        Atom.sync(jobs)
    }

    static func short(_ s: String, _ n: Int = 48) -> String {
        let t = s.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "\n", with: " ")
        return t.count > n ? String(t.prefix(n - 1)) + "…" : t
    }

    // MARK: Actions from Siri, widgets, Control Center

    /// joy://connect?url=…&key=… (from a Connect code or link): hook Joy up to
    /// JoyCreate. Kept in memory only, never in the shared app-group defaults.
    static var connect: (url: String, key: String)?

    static func open(_ url: URL) {
        if url.scheme == "joy", url.host == "connect" {
            let q = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
            let v = { (n: String) in q.first { $0.name == n }?.value ?? "" }
            connect = (v("url").isEmpty ? "https://joy.joymarketplace.io/v1" : v("url"), v("key"))
            runConnect()
            return
        }
        // joy://pair?… : JoyCreate's "Connect your phone" QR code (key, addresses,
        // Messages link). It holds a key, so it stays in memory and goes
        // straight to Joy, never through the shared app-group defaults.
        if url.scheme == "joy", url.host == "pair" {
            pair = url.absoluteString
            runPair()
            return
        }
        // joy://meet?i=joymeet-… : join that meeting.
        if url.scheme == "joy", url.host == "meet",
           let inv = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "i" })?.value {
            JoyShared.request(.ask(inv))
            runPending()
            return
        }
        // joy://join?c=joyspace-… : a Team Channels invite (a QR code in JoyCreate).
        if url.scheme == "joy", url.host == "join",
           let code = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "c" })?.value {
            JoyShared.request(.ask(code))
            runPending()
            return
        }
        if url.scheme == "joy", url.host == "scan" { _ = try? JoyScanner.open(); return }
        // joy://messages : a message alert was tapped.
        if url.scheme == "joy", url.host == "messages" {
            if pageReady, let web {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { web.evaluateJavaScript("pine.send({ type: 'open', app: 'messages' })") }
            }
            return
        }
        guard let a = JoyShared.Action(url: url) else { return }
        JoyShared.request(a)
        runPending()
    }

    /// Whether scanned text is something Joy opens: a joy:// link or an invite.
    static func understands(_ text: String) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return t.hasPrefix("joy://") || ["joymeet-", "joyspace-", "joylink-"].contains { t.hasPrefix($0) }
    }

    /// Acts on scanned text (see `understands`).
    static func take(_ text: String) {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.hasPrefix("joy://"), let u = URL(string: t) { open(u); return }
        JoyShared.request(.ask(t))
        runPending()
    }

    /// Joy says something on screen (a toast), from native code.
    static func say(_ text: String) {
        guard pageReady, let web else { return }
        let quoted = (try? JSONEncoder().encode(text)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
        web.evaluateJavaScript("window.pineSpace && pineSpace.say ? pineSpace.say(\(quoted), 5000) : 0")
    }

    static func pageLoaded() { pageReady = true; runConnect(); runPair(); runPending() }

    /// A scanned or opened joy://pair code waiting for the page.
    static var pair: String?

    static func runPair() {
        guard pageReady, let web, let code = pair else { return }
        pair = nil
        let quoted = (try? JSONEncoder().encode(code)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
        let js = "(function(){ if (!document.querySelector('.p-sheet')) pine.send({ type: 'open_joy' }); setTimeout(function(){ pine.ask(\(quoted)); }, 600); })()"
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { web.evaluateJavaScript(js) }
    }

    static func runConnect() {
        guard pageReady, let web, let c = connect else { return }
        connect = nil
        let a: [String: Any] = ["type": "joy_connect", "url": c.url, "key": c.key, "model": NSNull()]
        guard let d = try? JSONSerialization.data(withJSONObject: a), let j = String(data: d, encoding: .utf8) else { return }
        // Open Settings (where the Joy panel shows the result), then connect.
        let js = "pine.send({ type: 'open', app: 'settings' }); setTimeout(function(){ pine.send(\(j)); }, 500)"
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { web.evaluateJavaScript(js) }
    }

    static func runPending() {
        guard pageReady, let web, let a = JoyShared.takePending() else { return }
        let js: String
        switch a {
        case .talk: js = "window.pineVoice && pineVoice.start()"
        case .open: js = "0"
        case .morning: js = "window.pine && pine.ask('morning show', true)"
        case .focus(let m): js = "window.pine && pine.ask('focus for \(m) minutes', true)"
        case .ask(let q):
            let quoted = (try? JSONEncoder().encode(q)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
            js = "(function(){ if (!document.querySelector('.p-sheet')) pine.send({ type: 'open_joy' }); setTimeout(function(){ pine.ask(\(quoted)); }, 600); })()"
        }
        // A little later: the app may still be coming to the screen.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { web.evaluateJavaScript(js) }
    }
}

/// "Hey Siri, talk to Joy" and friends, offered without any setup.
struct JoyShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: TalkToJoyIntent(), phrases: [
            "Talk to \(.applicationName)", "Hey \(.applicationName)", "Open \(.applicationName) listening",
        ], shortTitle: "Talk to Joy", systemImageName: "mic.circle.fill")
        AppShortcut(intent: AskJoyIntent(), phrases: [
            "Ask \(.applicationName)", "Ask \(.applicationName) something",
        ], shortTitle: "Ask Joy", systemImageName: "bubble.left.and.text.bubble.right.fill")
        AppShortcut(intent: MorningShowIntent(), phrases: [
            "\(.applicationName) morning show", "Start my \(.applicationName) morning show",
        ], shortTitle: "Morning show", systemImageName: "sun.max.fill")
        AppShortcut(intent: JoyFocusIntent(), phrases: [
            "Start a \(.applicationName) focus bubble", "\(.applicationName) focus",
        ], shortTitle: "Focus bubble", systemImageName: "circle.dashed")
    }
}

// MARK: ATOM jobs: Live Activity and Joy Done alerts

enum Atom {
    struct Job: Decodable {
        var id: String
        var request: String
        var status: String?
        var summary: String?
        var waiting_on: String?
        var active: Bool { ["running", "queued", "waiting"].contains(status ?? "") }
    }

    static func jobs() -> [Job] {
        guard let d = try? Data(contentsOf: Pine.runtimeDir.appendingPathComponent("atom.json")) else { return [] }
        return (try? JSONDecoder().decode([Job].self, from: d)) ?? []
    }

    private static var seen: [String: String] {
        get { UserDefaults.standard.dictionary(forKey: "atom.seen") as? [String: String] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: "atom.seen") }
    }

    /// Start, update or end the Live Activity, and say "done" once per job.
    static func sync(_ jobs: [Job]) {
        var was = seen
        for j in jobs {
            let st = j.status ?? ""
            let before = was[j.id]
            if before != nil, before != st, st == "done" || st == "failed" { notifyDone(j) }
            was[j.id] = st
        }
        seen = was.filter { k, _ in jobs.contains { $0.id == k } }
        // Ask about notifications the first time ATOM has a job, not at first launch.
        if jobs.contains(where: { $0.active }), !UserDefaults.standard.bool(forKey: "atom.asked") {
            UserDefaults.standard.set(true, forKey: "atom.asked")
            askToNotify()
        }

        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        let running = Activity<AtomActivityAttributes>.activities
        for j in jobs {
            let st = j.status ?? ""
            let detail = st == "waiting" ? (j.waiting_on.map { "Waiting on: \($0)" } ?? "Joy needs your OK")
                : (st == "done" || st == "failed") ? JoyOutside.short(j.summary ?? "", 70) : ""
            let mine = running.first { $0.attributes.job == JoyOutside.short(j.request) }
            if j.active {
                let state = AtomActivityAttributes.ContentState(status: st, detail: detail, started: mine?.content.state.started ?? Date())
                if let mine {
                    Task { await mine.update(ActivityContent(state: state, staleDate: nil)) }
                } else if running.count < 3 {
                    _ = try? Activity.request(attributes: AtomActivityAttributes(job: JoyOutside.short(j.request)),
                                              content: ActivityContent(state: state, staleDate: Date().addingTimeInterval(4 * 3600)))
                }
            } else if let mine {
                let state = AtomActivityAttributes.ContentState(status: st, detail: detail, started: mine.content.state.started)
                Task { await mine.end(ActivityContent(state: state, staleDate: nil), dismissalPolicy: .after(Date().addingTimeInterval(30 * 60))) }
            }
        }
    }

    static func notifyDone(_ j: Job) {
        let c = UNMutableNotificationContent()
        c.title = j.status == "failed" ? "Joy couldn't finish" : "Joy finished"
        c.body = JoyOutside.short(j.summary?.isEmpty == false ? j.summary! : j.request, 140)
        c.sound = .default
        c.userInfo = ["url": JoyShared.Action.open.url.absoluteString]
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "atom-" + j.id, content: c, trigger: nil))
    }

    static func askToNotify() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
    }
}

/// Shows Joy Done alerts even while Joy is on screen; a tap opens Joy.
final class JoyNotifications: NSObject, UNUserNotificationCenterDelegate {
    static let shared = JoyNotifications()
    func userNotificationCenter(_ c: UNUserNotificationCenter, willPresent n: UNNotification,
                                withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner, .sound, .list])
    }
    func userNotificationCenter(_ c: UNUserNotificationCenter, didReceive r: UNNotificationResponse,
                                withCompletionHandler done: @escaping () -> Void) {
        if let s = r.notification.request.content.userInfo["url"] as? String, let u = URL(string: s) {
            DispatchQueue.main.async { JoyOutside.open(u) }
        }
        done()
    }
}
