import SwiftUI
import WebKit

/// The Aurora shell in a WKWebView. bridge.js posts taps to the "pine"
/// message handler; Rust answers with new HTML for `pine.render`.
struct ShellView: UIViewRepresentable {
    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.userContentController.add(context.coordinator, name: "pine")
        config.userContentController.add(context.coordinator, name: "voice")
        config.userContentController.add(context.coordinator, name: "native")
        config.userContentController.addUserScript(WKUserScript(source: Native.script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        config.userContentController.addUserScript(WKUserScript(source: JoyOutside.script, injectionTime: .atDocumentEnd, forMainFrameOnly: true))
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = []
        let web = WKWebView(frame: .zero, configuration: config)
        web.isOpaque = false
        web.backgroundColor = UIColor(red: 6 / 255, green: 7 / 255, blue: 26 / 255, alpha: 1)
        web.scrollView.isScrollEnabled = false
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.navigationDelegate = context.coordinator
        context.coordinator.web = web
        Voice.shared.web = web
        JoyOutside.web = web
        Pine.worker.async {
            let page = Pine.page()
            // A localhost origin gives the page working localStorage (tilt, focus,
            // morning show) and counts as a secure context.
            DispatchQueue.main.async { web.loadHTMLString(page, baseURL: URL(string: "http://localhost/")) }
        }
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            context.coordinator.post(#"{"type":"refresh"}"#)
            Native.startMotion(web)
            JoyOutside.runPending()
        }
        // Siri or a Control Center button asked for something while Joy was open.
        NotificationCenter.default.addObserver(forName: .joyAction, object: nil, queue: .main) { _ in
            JoyOutside.runPending()
        }
        // The mic and the voice stop whenever Joy is not on screen.
        NotificationCenter.default.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { _ in
            Voice.shared.pause()
            Native.stopMotion()
        }
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}

    final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
        weak var web: WKWebView?

        func userContentController(_ c: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let json = message.body as? String else { return }
            switch message.name {
            case "voice": Voice.shared.command(json)
            case "native":
                if json.contains(#""do":"snapshot""#),
                   let c = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] {
                    JoyOutside.snapshot(c)
                } else { Native.command(json) }
            default: post(json)
            }
        }

        // Tell the page what voice can do once it has loaded.
        func webView(_ w: WKWebView, didFinish n: WKNavigation!) {
            Voice.shared.emit("ready")
            Native.startMotion(w)
            JoyOutside.pageLoaded()
        }

        func post(_ json: String) {
            Pine.worker.async { [weak self] in
                let html = Pine.action(json)
                let quoted = (try? String(data: JSONEncoder().encode(html), encoding: .utf8)) ?? "\"\""
                DispatchQueue.main.async { self?.web?.evaluateJavaScript("pine.render(\(quoted))") }
            }
        }

        // The page is built locally; never navigate anywhere else.
        func webView(_ w: WKWebView, decidePolicyFor a: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            if a.navigationType == .other { return decisionHandler(.allow) }
            // A tapped web link opens in Safari.
            if let url = a.request.url, ["http", "https", "tel", "mailto", "sms"].contains(url.scheme ?? ""), url.host != "localhost" {
                UIApplication.shared.open(url)
            }
            decisionHandler(.cancel)
        }
    }
}
