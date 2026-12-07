import SwiftUI
import WebKit

/// The Aurora shell in a WKWebView. bridge.js posts taps to the "pine"
/// message handler; Rust answers with new HTML for `pine.render`.
struct ShellView: UIViewRepresentable {
    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.userContentController.add(context.coordinator, name: "pine")
        let web = WKWebView(frame: .zero, configuration: config)
        web.isOpaque = false
        web.backgroundColor = UIColor(red: 6 / 255, green: 7 / 255, blue: 26 / 255, alpha: 1)
        web.scrollView.isScrollEnabled = false
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.navigationDelegate = context.coordinator
        context.coordinator.web = web
        Pine.worker.async {
            let page = Pine.page()
            DispatchQueue.main.async { web.loadHTMLString(page, baseURL: nil) }
        }
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            context.coordinator.post(#"{"type":"refresh"}"#)
        }
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}

    final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
        weak var web: WKWebView?

        func userContentController(_ c: WKUserContentController, didReceive message: WKScriptMessage) {
            if let json = message.body as? String { post(json) }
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
            decisionHandler(a.navigationType == .other ? .allow : .cancel)
        }
    }
}
