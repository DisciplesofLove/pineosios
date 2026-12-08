import CallKit
import MessageUI
import NetworkExtension
import UIKit

/// PineOS hardware calls done with iOS APIs. Method names and shapes match
/// pine-hal's host backend (crates/pine-hal/src/host.rs). iOS is stricter
/// than Android: calls and texts always end with you tapping in Apple's own
/// screen, and apps can't read texts or list nearby Wi-Fi. Those return a
/// plain sentence that the shell shows.
enum IOSPlatform {
    struct Refusal: Error { let message: String }

    /// The C struct handed to pineos_start. Callbacks arrive on PineOS's
    /// worker thread, never the main thread, so UI work hops to main.
    static func cPlatform() -> PinePlatform {
        PinePlatform(
            ctx: nil,
            name: UnsafePointer(strdup("ios")),
            call: { _, method, args in
                let m = method.map { String(cString: $0) } ?? ""
                let a = args.map { String(cString: $0) } ?? "{}"
                return strdup(IOSPlatform.reply(m, a))
            },
            free_reply: { _, p in free(p) }
        )
    }

    static func reply(_ method: String, _ argsJson: String) -> String {
        let args = (try? JSONSerialization.jsonObject(with: Data(argsJson.utf8))) as? [String: Any] ?? [:]
        let out: [String: Any]
        do { out = ["ok": try handle(method, args) ?? NSNull()] }
        catch let r as Refusal { out = ["error": r.message] }
        catch { out = ["error": error.localizedDescription] }
        let data = (try? JSONSerialization.data(withJSONObject: out, options: [.fragmentsAllowed])) ?? Data()
        return String(data: data, encoding: .utf8) ?? #"{"error":"encoding failed"}"#
    }

    static func handle(_ method: String, _ a: [String: Any]) throws -> Any? {
        switch method {
        case "phone.dial": return try dial(a["number"] as? String ?? "")
        case "phone.hangup": throw Refusal(message: "iOS doesn't let apps end calls. Use the call screen.")
        case "phone.state": return ["state": callState()]
        case "sms.send": return try compose(to: a["to"] as? String ?? "", body: a["body"] as? String ?? "")
        case "sms.inbox": throw Refusal(message: "iOS doesn't let apps read your texts. Open Messages to see them.")
        case "wifi.scan": throw Refusal(message: "iOS doesn't let apps list nearby Wi-Fi. Use Settings > Wi-Fi to see networks.")
        case "wifi.connect": return try join(ssid: a["ssid"] as? String ?? "", psk: a["psk"] as? String)
        case "wifi.current": return ["connected": currentSSID().map { $0 as Any } ?? NSNull()]
        case "power.battery": return battery()
        case "phone.answer": throw Refusal(message: "Answer on the iPhone's call screen.")
        case "phone.calls", "calllog.recent": return [Any]()
        case "browser.open": return try openPage(a["url"] as? String ?? "", package: a["package"] as? String)
        case "apps.list": return installedApps()
        case "apps.open": return try openApp(a["package"] as? String ?? "")
        case "meet.open": return try openMeet(a["url"] as? String ?? "", title: a["title"] as? String ?? "Joy Meet")
        case "intent.facetime": return try facetime(a["to"] as? String ?? "", audio: a["audio"] as? Bool ?? false)
        case "intent.navigate": return try navigate(a["to"] as? String ?? "")
        case "intent.play": return try play(a["query"] as? String ?? "")
        case "intent.store": return try store(a["query"] as? String ?? "")
        case "intent.camera": return try camera()
        case "intent.share": return try share(a["text"] as? String ?? "")
        case "intent.email": return try email(to: a["to"] as? String ?? "", subject: a["subject"] as? String ?? "", body: a["body"] as? String ?? "")
        case "location.get": return try location()
        case "scan.open": return try JoyScanner.open()
        case "ai.ask": return try OnDeviceAI.ask(a["prompt"] as? String ?? "", history: a["history"] as? [[String: Any]] ?? [])
        case "notifications.list", "notifications.reply", "notifications.dismiss", "notifications.access":
            throw Refusal(message: "iPhone keeps other apps' notifications private. Joy shows its own.")
        case "sim.info", "network.info", "carrier.profile":
            throw Refusal(message: "iPhone keeps SIM and carrier settings in Settings > Cellular.")
        case "recorder.start", "recorder.stop": throw Refusal(message: "iPhone doesn't let apps record phone calls.")
        default: throw Refusal(message: "Joy can't do that on iPhone yet (\(method)).")
        }
    }

    // MARK: Calls

    static func dial(_ number: String) throws -> Any? {
        let digits = number.filter { "0123456789+*#".contains($0) }
        guard let url = URL(string: "tel:\(digits)"), !digits.isEmpty else { throw Refusal(message: "That isn't a phone number.") }
        DispatchQueue.main.sync { UIApplication.shared.open(url) } // iOS shows its own "Call?" prompt
        return nil
    }

    static let observer = CXCallObserver()

    static func callState() -> String {
        for c in observer.calls where !c.hasEnded {
            if c.hasConnected { return "active" }
            return c.isOutgoing ? "dialing" : "ringing"
        }
        return "idle"
    }

    // MARK: Texts

    final class ComposeDelegate: NSObject, MFMessageComposeViewControllerDelegate {
        func messageComposeViewController(_ c: MFMessageComposeViewController, didFinishWith result: MessageComposeResult) {
            c.dismiss(animated: true)
        }
    }
    static let composeDelegate = ComposeDelegate()

    static func compose(to: String, body: String) throws -> Any? {
        try DispatchQueue.main.sync {
            guard MFMessageComposeViewController.canSendText() else { throw Refusal(message: "This device can't send texts.") }
            guard let top = topController() else { throw Refusal(message: "Joy isn't on screen.") }
            let vc = MFMessageComposeViewController()
            vc.recipients = [to]
            vc.body = body
            vc.messageComposeDelegate = composeDelegate
            top.present(vc, animated: true)
        }
        return ["note": "Tap Send in Messages to finish."]
    }

    static func topController() -> UIViewController? {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        var vc = scene?.windows.first { $0.isKeyWindow }?.rootViewController
        while let p = vc?.presentedViewController { vc = p }
        return vc
    }

    // MARK: Wi-Fi

    static func join(ssid: String, psk: String?) throws -> Any? {
        let conf = psk.map { NEHotspotConfiguration(ssid: ssid, passphrase: $0, isWEP: false) } ?? NEHotspotConfiguration(ssid: ssid)
        conf.joinOnce = false
        let done = DispatchSemaphore(value: 0)
        var failure: Error?
        NEHotspotConfigurationManager.shared.apply(conf) { e in
            if let e = e as NSError?, !(e.domain == NEHotspotConfigurationErrorDomain && e.code == NEHotspotConfigurationError.alreadyAssociated.rawValue) {
                failure = e
            }
            done.signal()
        }
        if done.wait(timeout: .now() + 30) == .timedOut { throw Refusal(message: "Joining \(ssid) timed out.") }
        if let failure { throw Refusal(message: "Couldn't join \(ssid): \(failure.localizedDescription)") }
        return nil
    }

    static func currentSSID() -> String? {
        let done = DispatchSemaphore(value: 0)
        var ssid: String?
        NEHotspotNetwork.fetchCurrent { n in ssid = n?.ssid; done.signal() }
        _ = done.wait(timeout: .now() + 2)
        return ssid
    }

    // MARK: Power

    static func battery() -> [String: Any] {
        DispatchQueue.main.sync {
            let d = UIDevice.current
            d.isBatteryMonitoringEnabled = true
            let pct = d.batteryLevel < 0 ? 100 : Int((d.batteryLevel * 100).rounded())
            return ["percent": pct, "charging": d.batteryState == .charging || d.batteryState == .full]
        }
    }
}
