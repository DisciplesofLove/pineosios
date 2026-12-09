import AVFoundation
import UIKit
import WebKit

/// A Joy Meet call on the iPhone. The meeting's own page (served by the
/// host's JoyCreate, reached peer to peer through a port on this phone)
/// runs in a web view with the camera and microphone.
final class JoyMeetController: UIViewController, WKUIDelegate, WKNavigationDelegate {
    let url: URL
    let name: String
    private var web: WKWebView!

    init(url: URL, title: String) {
        self.url = url
        self.name = title
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }
    required init?(coder: NSCoder) { fatalError() }

    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.04, green: 0.035, blue: 0.09, alpha: 1)
        let conf = WKWebViewConfiguration()
        conf.allowsInlineMediaPlayback = true
        conf.mediaTypesRequiringUserActionForPlayback = []
        web = WKWebView(frame: .zero, configuration: conf)
        web.uiDelegate = self
        web.navigationDelegate = self
        web.isOpaque = false
        web.backgroundColor = .clear
        web.scrollView.backgroundColor = .clear
        web.translatesAutoresizingMaskIntoConstraints = false

        let bar = UIView()
        bar.translatesAutoresizingMaskIntoConstraints = false
        let label = UILabel()
        label.text = name
        label.textColor = .white
        label.font = .systemFont(ofSize: 17, weight: .semibold)
        label.translatesAutoresizingMaskIntoConstraints = false
        var cfg = UIButton.Configuration.filled()
        cfg.title = "Leave"
        cfg.baseBackgroundColor = UIColor(red: 1, green: 0.37, blue: 0.47, alpha: 1)
        cfg.cornerStyle = .capsule
        let leave = UIButton(configuration: cfg, primaryAction: UIAction { [weak self] _ in self?.leave() })
        leave.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(label); bar.addSubview(leave)
        view.addSubview(bar); view.addSubview(web)
        let g = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: g.topAnchor), bar.leadingAnchor.constraint(equalTo: g.leadingAnchor, constant: 16),
            bar.trailingAnchor.constraint(equalTo: g.trailingAnchor, constant: -16), bar.heightAnchor.constraint(equalToConstant: 48),
            label.leadingAnchor.constraint(equalTo: bar.leadingAnchor), label.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: leave.leadingAnchor, constant: -12),
            leave.trailingAnchor.constraint(equalTo: bar.trailingAnchor), leave.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            web.topAnchor.constraint(equalTo: bar.bottomAnchor), web.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.trailingAnchor), web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        UIApplication.shared.isIdleTimerDisabled = true   // the screen stays on in a call
        web.load(URLRequest(url: url))
    }

    func leave() {
        UIApplication.shared.isIdleTimerDisabled = false
        // Loading a blank page ends the call for the others right away.
        web.loadHTMLString("", baseURL: nil)
        dismiss(animated: true)
    }

    /// iOS already asked for the camera and microphone for Joy itself; the
    /// meeting page (on this phone's own port) doesn't ask a second time.
    func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin, initiatedByFrame frame: WKFrameInfo,
                 type: WKMediaCaptureType, decisionHandler: @escaping (WKPermissionDecision) -> Void) {
        decisionHandler(origin.host == "127.0.0.1" ? .grant : .prompt)
    }

    /// The call stays on the meeting's page; other links open in Safari.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        if let u = action.request.url, action.navigationType == .linkActivated, u.host != "127.0.0.1" {
            UIApplication.shared.open(u)
            return decisionHandler(.cancel)
        }
        decisionHandler(.allow)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        let html = "<body style='background:#0a0918;color:#fff;font:17px -apple-system;padding:32px'>I couldn't reach the meeting. Check that the host's JoyCreate is open, then try the invite again.</body>"
        webView.loadHTMLString(html, baseURL: nil)
    }
}

extension IOSPlatform {
    static func openMeet(_ url: String, title: String) throws -> Any? {
        guard let u = URL(string: url), u.host == "127.0.0.1" else { throw Refusal(message: "That isn't a Joy Meet link.") }
        // Ask for the camera and microphone before the call page loads, so the
        // page never starts with them silently refused.
        let cam = allowCapture(.video)
        let mic = allowCapture(.audio)
        if !cam && !mic {
            JoyPhotos.turnedOff("The camera and microphone are turned off for Joy", "iPhone only asks once, so they have to be turned on in Settings: tap Open Settings, turn on Camera and Microphone, then come back and join again.")
            throw Refusal(message: "The camera and microphone are turned off for Joy.")
        }
        try main {
            guard let top = topController() else { throw Refusal(message: "Joy isn't on screen.") }
            top.present(JoyMeetController(url: u, title: title), animated: true)
        }
        return ["opened": true]
    }
}
