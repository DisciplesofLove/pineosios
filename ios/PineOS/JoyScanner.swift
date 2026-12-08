import UIKit
import VisionKit

/// Scan to connect: JoyCreate on the PC shows a QR code for connecting the
/// phone, joining a team space or joining a meeting. The iPhone's own Camera
/// app opens those (they are joy:// links); this is the same from inside
/// Joy ("scan a code").
@MainActor
final class JoyScanner: NSObject, DataScannerViewControllerDelegate {
    static let shared = JoyScanner()
    private var done = false

    /// Called on the worker thread by the platform call `scan.open`.
    nonisolated static func open() throws -> Any {
        Task { @MainActor in shared.present() }
        return ["open": true]
    }

    private func present() {
        guard DataScannerViewController.isSupported, DataScannerViewController.isAvailable,
              let top = IOSPlatform.topController() else {
            // No camera permission yet (or no camera): the Camera app reads the same codes.
            JoyOutside.say("I can't use the camera here. Open the iPhone's Camera app and point it at the code instead.")
            return
        }
        done = false
        let vc = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], qualityLevel: .balanced,
                                           recognizesMultipleItems: false, isHighFrameRateTrackingEnabled: false, isHighlightingEnabled: true)
        vc.delegate = self
        let close = UIButton(type: .system)
        close.setTitle("Close", for: .normal)
        close.titleLabel?.font = .boldSystemFont(ofSize: 17)
        close.tintColor = .white
        close.backgroundColor = UIColor.black.withAlphaComponent(0.5)
        close.layer.cornerRadius = 18
        close.contentEdgeInsets = UIEdgeInsets(top: 8, left: 16, bottom: 8, right: 16)
        close.translatesAutoresizingMaskIntoConstraints = false
        close.addAction(UIAction { [weak vc] _ in vc?.dismiss(animated: true) }, for: .touchUpInside)
        vc.view.addSubview(close)
        NSLayoutConstraint.activate([
            close.topAnchor.constraint(equalTo: vc.view.safeAreaLayoutGuide.topAnchor, constant: 12),
            close.trailingAnchor.constraint(equalTo: vc.view.safeAreaLayoutGuide.trailingAnchor, constant: -16),
        ])
        top.present(vc, animated: true) { try? vc.startScanning() }
    }

    func dataScanner(_ scanner: DataScannerViewController, didAdd added: [RecognizedItem], allItems: [RecognizedItem]) {
        guard !done else { return }
        for item in added {
            guard case .barcode(let code) = item, let text = code.payloadStringValue, JoyOutside.understands(text) else { continue }
            done = true
            scanner.stopScanning()
            Native.haptic("done")
            scanner.dismiss(animated: true) { JoyOutside.take(text) }
            return
        }
    }
}
