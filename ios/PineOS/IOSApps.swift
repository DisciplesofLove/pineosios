import AVFoundation
import CoreLocation
import MessageUI
import SafariServices
import UIKit

/// The rest of what Joy's buttons need on iPhone: open apps and web pages,
/// directions, music, the App Store, camera, sharing, email and location.
/// (Calls, texts, Wi-Fi and battery are in IOSPlatform.swift.)
extension IOSPlatform {
    typealias App = (name: String, link: String, android: String, always: Bool)

    /// Apps Joy can open by name. `link` is the app's own URL scheme;
    /// `android` is the id the Joy Store uses for the same app.
    /// Apple's own apps are listed always; others only when installed.
    static let apps: [App] = [
        ("Camera", "camera", "", true),
        ("Maps", "maps://", "", true),
        ("Music", "music://", "", true),
        ("Photos", "photos-redirect://", "", true),
        ("Calendar (iPhone)", "calshow://", "", true),
        ("Notes (iPhone)", "mobilenotes://", "", true),
        ("Reminders", "x-apple-reminderkit://", "", true),
        ("FaceTime", "facetime://", "", true),
        ("App Store", "itms-apps://", "", true),
        ("Podcasts", "podcasts://", "", true),
        ("Wallet", "shoebox://", "", true),
        ("Files (iPhone)", "shareddocuments://", "", true),
        ("Health", "x-apple-health://", "", true),
        ("Books", "ibooks://", "", true),
        ("News", "applenews://", "", true),
        ("Shortcuts", "shortcuts://", "", true),
        ("Find My", "findmy://", "", true),
        ("DuckDuckGo", "ddgQuickLink://", "com.duckduckgo.mobile.android", false),
        ("WhatsApp", "whatsapp://", "com.whatsapp", false),
        ("Telegram", "tg://", "org.telegram.messenger", false),
        ("Instagram", "instagram://", "com.instagram.android", false),
        ("Facebook", "fb://", "com.facebook.katana", false),
        ("Messenger", "fb-messenger://", "com.facebook.orca", false),
        ("YouTube", "youtube://", "com.google.android.youtube", false),
        ("Spotify", "spotify://", "com.spotify.music", false),
        ("X", "twitter://", "com.twitter.android", false),
        ("TikTok", "snssdk1233://", "com.zhiliaoapp.musically", false),
        ("Snapchat", "snapchat://", "com.snapchat.android", false),
        ("Google Maps", "comgooglemaps://", "com.google.android.apps.maps", false),
        ("Gmail", "googlegmail://", "com.google.android.gm", false),
        ("Google", "google://", "com.google.android.googlequicksearchbox", false),
        ("Google Drive", "googledrive://", "com.google.android.apps.docs", false),
        ("Google Docs", "googledocs://", "com.google.android.apps.docs.editors.docs", false),
        ("Google Photos", "googlephotos://", "com.google.android.apps.photos", false),
        ("Google Calendar", "googlecalendar://", "com.google.android.calendar", false),
        ("YouTube Music", "youtubemusic://", "com.google.android.apps.youtube.music", false),
        ("Threads", "barcelona://", "com.instagram.barcelona", false),
        ("Chrome", "googlechrome://", "com.android.chrome", false),
        ("Netflix", "nflx://", "com.netflix.mediaclient", false),
        ("Uber", "uber://", "com.ubercab", false),
        ("Lyft", "lyft://", "me.lyft.android", false),
        ("Zoom", "zoomus://", "us.zoom.videomeetings", false),
        ("Slack", "slack://", "com.Slack", false),
        ("Discord", "discord://", "com.discord", false),
        ("Cash App", "cashme://", "com.squareup.cash", false),
        ("Venmo", "venmo://", "com.venmo", false),
        ("Amazon", "com.amazon.mobile.shopping://", "com.amazon.mShop.android.shopping", false),
        ("Waze", "waze://", "com.waze", false),
        ("Teams", "msteams://", "com.microsoft.teams", false),
        ("Outlook", "ms-outlook://", "com.microsoft.office.outlook", false),
        ("Signal", "sgnl://", "org.thoughtcrime.securesms", false),
        ("LinkedIn", "linkedin://", "com.linkedin.android", false),
        ("Pinterest", "pinterest://", "com.pinterest", false),
        ("Reddit", "reddit://", "com.reddit.frontpage", false),
        ("PayPal", "paypal://", "com.paypal.android.p2pmobile", false),
    ]

    static func main<T>(_ work: () throws -> T) rethrows -> T {
        if Thread.isMainThread { return try work() }
        return try DispatchQueue.main.sync(execute: work)
    }

    static func has(_ link: String) -> Bool {
        guard let u = URL(string: link) else { return false }
        return main { UIApplication.shared.canOpenURL(u) }
    }

    /// Open a link in whichever app owns it. False when nothing can.
    @discardableResult
    static func openLink(_ s: String, appOnly: Bool = false) -> Bool {
        guard let u = URL(string: s) else { return false }
        let done = DispatchSemaphore(value: 0)
        var ok = false
        DispatchQueue.main.async {
            UIApplication.shared.open(u, options: appOnly ? [.universalLinksOnly: true] : [:]) { ok = $0; done.signal() }
        }
        _ = done.wait(timeout: .now() + 5)
        return ok
    }

    static func q(_ s: String) -> String {
        var ok = CharacterSet.urlQueryAllowed
        ok.remove(charactersIn: "&+=?#")
        return s.addingPercentEncoding(withAllowedCharacters: ok) ?? ""
    }

    static func installedApps() -> [[String: String]] {
        apps.filter { $0.always || has($0.link) }.map { ["name": $0.name, "package": "ios:" + $0.link] }
    }

    static func openApp(_ package: String) throws -> Any? {
        let link: String
        if package.hasPrefix("ios:") { link = String(package.dropFirst(4)) }
        else if let a = apps.first(where: { !$0.android.isEmpty && $0.android == package }) { link = a.link }
        else { throw Refusal(message: "I can't open that app on iPhone. Find it on your iPhone's home screen.") }
        if link == "camera" { return try camera() }
        guard openLink(link) else {
            let name = apps.first { $0.link == link }?.name ?? "That app"
            throw Refusal(message: "\(name) isn't on this iPhone. Say \"install \(name)\" and I'll show it in the App Store.")
        }
        return ["opened": true]
    }

    /// A web page: in the app that owns the link when it's installed
    /// (Telegram, YouTube …), otherwise in a Safari sheet inside Joy.
    static func openPage(_ url: String, package: String?) throws -> Any? {
        var s = url.trimmingCharacters(in: .whitespaces)
        if !s.contains("://") {
            s = s.contains(".") && !s.contains(" ") ? "https://" + s : "https://duckduckgo.com/?q=" + q(s)
        }
        guard let u = URL(string: s), let scheme = u.scheme?.lowercased() else { throw Refusal(message: "That isn't a web address.") }
        if scheme != "http" && scheme != "https" {
            guard openLink(s) else { throw Refusal(message: "Nothing on this iPhone opens that link.") }
            return ["opened": true]
        }
        // A Joy Store app's front page: the app itself when it's on this iPhone.
        // Front pages often aren't links the app claims, so ask for it by its own scheme.
        if u.path.isEmpty || u.path == "/", let package, !package.isEmpty,
           let app = apps.first(where: { $0.android == package }), openLink(app.link) { return ["opened": true] }
        // http pages inside the home network (JoyCreate's made files) and plain web pages.
        if openLink(s, appOnly: true) { return ["opened": true] }
        try main {
            guard let top = topController() else { throw Refusal(message: "Joy isn't on screen.") }
            let vc = SFSafariViewController(url: u)
            vc.preferredControlTintColor = UIColor(red: 0.55, green: 0.49, blue: 1, alpha: 1)
            top.present(vc, animated: true)
        }
        return ["opened": true]
    }

    /// FaceTime video or audio with a number or email. iOS shows its own call screen.
    static func facetime(_ to: String, audio: Bool) throws -> Any? {
        let who = to.contains("@") ? to : to.filter { "0123456789+".contains($0) }
        guard !who.isEmpty else { throw Refusal(message: "I need a number or email to FaceTime.") }
        guard openLink((audio ? "facetime-audio://" : "facetime://") + q(who)) else { throw Refusal(message: "FaceTime isn't available on this device.") }
        return ["opened": true]
    }

    static func navigate(_ to: String) throws -> Any? {
        guard openLink("maps://?daddr=\(q(to))&dirflg=d") else { throw Refusal(message: "I couldn't open Maps.") }
        return ["opened": true]
    }

    static func play(_ what: String) throws -> Any? {
        if has("spotify://"), openLink("spotify:search:\(q(what))") { return ["opened": true] }
        guard openLink("music://music.apple.com/search?term=\(q(what))") || openLink("https://music.apple.com/search?term=\(q(what))") else {
            throw Refusal(message: "I couldn't open Music.")
        }
        return ["opened": true]
    }

    static func store(_ query: String) throws -> Any? {
        let link = query.isEmpty ? "itms-apps://" : "itms-apps://search.itunes.apple.com/WebObjects/MZSearch.woa/wa/search?media=software&term=\(q(query))"
        guard openLink(link) else { throw Refusal(message: "I couldn't open the App Store.") }
        return ["opened": true]
    }

    // MARK: Camera

    final class CameraDelegate: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        func imagePickerController(_ p: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            // After the camera has closed, so a "not saved" message has a screen to show on.
            let img = info[.originalImage] as? UIImage
            let url = info[.mediaURL] as? URL
            p.dismiss(animated: true) {
                if let img { JoyPhotos.save(image: img) } else if let url { JoyPhotos.save(video: url) }
            }
        }
        func imagePickerControllerDidCancel(_ p: UIImagePickerController) { p.dismiss(animated: true) }
    }
    static let cameraDelegate = CameraDelegate()

    /// Opens the iPhone's camera to take a photo or a video (saved to Photos).
    /// Says plainly why when it can't: no camera, or the camera turned off
    /// for Joy in Settings (then Settings opens on Joy's page).
    static func camera() throws -> Any? {
        guard main({ UIImagePickerController.isSourceTypeAvailable(.camera) }) else { throw Refusal(message: "This device has no camera.") }
        guard allowCapture(.video) else {
            JoyPhotos.turnedOff("The camera is turned off for Joy", "iPhone only asks once, so it has to be turned on in Settings: tap Open Settings, turn on Camera, then come back and tap Camera again.")
            throw Refusal(message: "The camera is turned off for Joy.")
        }
        try main {
            guard let top = topController() else { throw Refusal(message: "Joy isn't on screen.") }
            let vc = UIImagePickerController()
            vc.sourceType = .camera
            // Photo and video, when the phone offers both.
            vc.mediaTypes = UIImagePickerController.availableMediaTypes(for: .camera) ?? ["public.image"]
            vc.delegate = cameraDelegate
            vc.modalPresentationStyle = .fullScreen
            top.present(vc, animated: true)
        }
        return ["opened": true]
    }

    /// Whether Joy may use the camera or microphone, asking the first time.
    /// Call off the main thread (it waits for the person's answer).
    static func allowCapture(_ kind: AVMediaType) -> Bool {
        switch AVCaptureDevice.authorizationStatus(for: kind) {
        case .authorized: return true
        case .notDetermined:
            if Thread.isMainThread { return true }  // the system asks when the camera opens
            let done = DispatchSemaphore(value: 0)
            let box = Answer()
            AVCaptureDevice.requestAccess(for: kind) { ok in box.ok = ok; done.signal() }
            done.wait()
            return box.ok
        default: return false
        }
    }
    private final class Answer: @unchecked Sendable { var ok = false }

    // MARK: Share and email

    static func share(_ text: String) throws -> Any? {
        try main {
            guard let top = topController() else { throw Refusal(message: "Joy isn't on screen.") }
            let vc = UIActivityViewController(activityItems: [text], applicationActivities: nil)
            vc.popoverPresentationController?.sourceView = top.view
            top.present(vc, animated: true)
        }
        return ["opened": true]
    }

    final class MailDelegate: NSObject, MFMailComposeViewControllerDelegate {
        func mailComposeController(_ c: MFMailComposeViewController, didFinishWith result: MFMailComposeResult, error: Error?) { c.dismiss(animated: true) }
    }
    static let mailDelegate = MailDelegate()

    /// A ready-to-send email in Apple's own sheet. Sending is your tap.
    static func email(to: String, subject: String, body: String) throws -> Any? {
        let shown: Bool = try main {
            guard MFMailComposeViewController.canSendMail() else { return false }
            guard let top = topController() else { throw Refusal(message: "Joy isn't on screen.") }
            let vc = MFMailComposeViewController()
            if !to.isEmpty { vc.setToRecipients(to.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }) }
            vc.setSubject(subject)
            vc.setMessageBody(body, isHTML: false)
            vc.mailComposeDelegate = mailDelegate
            top.present(vc, animated: true)
            return true
        }
        if shown { return ["opened": true] }
        // No Mail account: hand it to Gmail or whatever answers mailto.
        if has("googlegmail://"), openLink("googlegmail://co?to=\(q(to))&subject=\(q(subject))&body=\(q(body))") { return ["opened": true] }
        guard openLink("mailto:\(q(to))?subject=\(q(subject))&body=\(q(body))") else {
            throw Refusal(message: "Set up an email account in the iPhone's Mail app first.")
        }
        return ["opened": true]
    }

    // MARK: Location

    final class Locator: NSObject, CLLocationManagerDelegate {
        let manager = CLLocationManager()
        var waiting: [(CLLocation?) -> Void] = []
        override init() { super.init(); manager.delegate = self; manager.desiredAccuracy = kCLLocationAccuracyHundredMeters }
        func ask(_ done: @escaping (CLLocation?) -> Void) {
            waiting.append(done)
            switch manager.authorizationStatus {
            case .notDetermined: manager.requestWhenInUseAuthorization()
            case .denied, .restricted: finish(nil)
            default: manager.requestLocation()
            }
        }
        func finish(_ l: CLLocation?) { let w = waiting; waiting = []; w.forEach { $0(l) } }
        func locationManagerDidChangeAuthorization(_ m: CLLocationManager) {
            guard !waiting.isEmpty else { return }
            switch m.authorizationStatus {
            case .authorizedWhenInUse, .authorizedAlways: m.requestLocation()
            case .notDetermined: break
            default: finish(nil)
            }
        }
        func locationManager(_ m: CLLocationManager, didUpdateLocations l: [CLLocation]) { finish(l.last) }
        func locationManager(_ m: CLLocationManager, didFailWithError error: Error) { finish(m.location) }
    }
    static var locator: Locator?

    static func location() throws -> Any? {
        let done = DispatchSemaphore(value: 0)
        var found: CLLocation?
        DispatchQueue.main.async {
            if locator == nil { locator = Locator() }
            locator?.ask { found = $0; done.signal() }
        }
        _ = done.wait(timeout: .now() + 25)
        guard let l = found else { throw Refusal(message: "I can't see where you are. Allow Location for Joy in the iPhone's Settings.") }
        return ["lat": l.coordinate.latitude, "lon": l.coordinate.longitude, "accuracy": l.horizontalAccuracy, "altitude": l.altitude]
    }
}
