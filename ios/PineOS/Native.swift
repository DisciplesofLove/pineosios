import CoreMotion
import UIKit
import WebKit

/// iPhone pieces the Joy pages ask for that aren't voice or hardware:
/// sharing and saving pictures (Joy Space postcards), and the phone's tilt
/// and shake for Joy Space. WKWebView pages can't read motion without a
/// permission prompt, so the app reads it with Core Motion and hands it to
/// the page as ordinary deviceorientation / devicemotion events.
enum Native {
    /// Runs before the page's own scripts.
    static let script = """
    // iPhone: iOS draws its own status bar (time, signal, battery) over the
    // top of the screen, so the shell's copy is hidden and its room kept.
    document.documentElement.classList.add('pm-ios');
    (function () {
      const st = document.createElement('style');
      st.textContent = 'html.pm-ios .p-status{visibility:hidden;min-height:0!important;height:max(env(safe-area-inset-top),20px)!important;padding:0!important}html.pm-ios .p-heyjoy{display:none!important}';
      document.documentElement.appendChild(st);
    })();
    window.PineIOS = {
      sharePicture: (url, name, text) => webkit.messageHandlers.native.postMessage(JSON.stringify({ do: 'share', url, name, text: text || '' })),
      savePicture: (url, saved) => webkit.messageHandlers.native.postMessage(JSON.stringify({ do: 'save', url, name: saved || '' })),
    };
    // A light tap feel on anything that can be pressed.
    addEventListener('click', e => {
      const t = e.target && e.target.closest && e.target.closest('button,a,[data-call],[data-act],[data-open],[role="button"],.pm-tile,.pm-bot');
      if (t && !t.disabled) webkit.messageHandlers.native.postMessage('{"do":"haptic","kind":"tap"}');
    }, { capture: true, passive: true });
    window.__pmMotion = (a, b, g, x, y, z) => {
      try {
        dispatchEvent(new DeviceOrientationEvent('deviceorientation', { alpha: a, beta: b, gamma: g }));
        dispatchEvent(new DeviceMotionEvent('devicemotion', { accelerationIncludingGravity: { x, y, z } }));
      } catch (_) {}
    };
    """

    static func command(_ json: String) {
        guard let c = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] else { return }
        if c["do"] as? String == "haptic" { return haptic(c["kind"] as? String ?? "tap") }
        guard let url = c["url"] as? String, let image = picture(url) else { return }
        switch c["do"] as? String {
        case "share": share(image, text: c["text"] as? String ?? "")
        case "save": UIImageWriteToSavedPhotosAlbum(image, nil, nil, nil)
        default: break
        }
    }

    private static let tap = UIImpactFeedbackGenerator(style: .light)
    private static let note = UINotificationFeedbackGenerator()

    /// "tap" for a press, "done" / "oops" for how something went.
    static func haptic(_ kind: String) {
        switch kind {
        case "done": note.notificationOccurred(.success)
        case "oops": note.notificationOccurred(.warning)
        default: tap.impactOccurred(intensity: 0.7); tap.prepare()
        }
    }

    static func picture(_ dataUrl: String) -> UIImage? {
        guard let comma = dataUrl.firstIndex(of: ","),
              let data = Data(base64Encoded: String(dataUrl[dataUrl.index(after: comma)...])) else { return nil }
        return UIImage(data: data)
    }

    static func share(_ image: UIImage, text: String) {
        var items: [Any] = [image]
        if !text.isEmpty { items.append(text) }
        let vc = UIActivityViewController(activityItems: items, applicationActivities: nil)
        guard let top = IOSPlatform.topController() else { return }
        vc.popoverPresentationController?.sourceView = top.view
        top.present(vc, animated: true)
    }

    // MARK: Tilt and shake

    private static let motion = CMMotionManager()

    static func startMotion(_ web: WKWebView) {
        guard motion.isDeviceMotionAvailable, !motion.isDeviceMotionActive else { return }
        motion.deviceMotionUpdateInterval = 1.0 / 20
        motion.startDeviceMotionUpdates(to: .main) { [weak web] m, _ in
            guard let m, let web else { return }
            let deg = 180 / Double.pi
            let a = m.attitude.yaw * deg, b = m.attitude.pitch * deg, g = m.attitude.roll * deg
            // Web pages get m/s², gravity included.
            let x = (m.gravity.x + m.userAcceleration.x) * 9.81
            let y = (m.gravity.y + m.userAcceleration.y) * 9.81
            let z = (m.gravity.z + m.userAcceleration.z) * 9.81
            let js = String(format: "window.__pmMotion&&__pmMotion(%.2f,%.2f,%.2f,%.2f,%.2f,%.2f)", a, b, g, x, y, z)
            web.evaluateJavaScript(js)
        }
    }

    static func stopMotion() { motion.stopDeviceMotionUpdates() }
}
