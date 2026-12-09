import Photos
import UIKit

/// Saving what Joy's camera takes (and Joy Space postcards) to Photos.
///
/// iOS asks "Allow Joy to add to Photos?" only once. If the answer was
/// "Don't Allow", nothing Joy does can bring that question back, so every
/// time a save is blocked Joy says so and offers the way to Settings. The
/// picture is never lost: it waits in Joy's own folder and goes to Photos
/// by itself as soon as Photos is turned on for Joy.
enum JoyPhotos {
    /// Pictures and videos that are not in Photos yet.
    static let waiting: URL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Waiting for Photos")

    // Main thread only.
    private static var watching = false
    private static var busy = Set<String>()

    /// Start looking for waiting pictures each time Joy comes to the front
    /// (for example on the way back from Settings).
    static func watch() {
        DispatchQueue.main.async {
            guard !watching else { return }
            watching = true
            NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in moveWaiting() }
            moveWaiting()
        }
    }

    static func save(image: UIImage) {
        guard let data = image.jpegData(compressionQuality: 0.95), let file = place("jpg") else { return }
        do { try data.write(to: file) } catch { return }
        DispatchQueue.main.async { store(file, quiet: false) }
    }

    static func save(video: URL) {
        guard let file = place(video.pathExtension.isEmpty ? "mov" : video.pathExtension) else { return }
        do { try FileManager.default.copyItem(at: video, to: file) } catch { return }
        DispatchQueue.main.async { store(file, quiet: false) }
    }

    private static func place(_ ext: String) -> URL? {
        try? FileManager.default.createDirectory(at: waiting, withIntermediateDirectories: true)
        let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd HH.mm.ss"; f.locale = Locale(identifier: "en_US_POSIX")
        return waiting.appendingPathComponent("Joy \(f.string(from: Date())) \(Int.random(in: 100...999)).\(ext)")
    }

    private static func isVideo(_ file: URL) -> Bool { !["jpg", "jpeg", "png", "heic"].contains(file.pathExtension.lowercased()) }

    /// Puts one waiting file into Photos, asking the first time. Main thread.
    private static func store(_ file: URL, quiet: Bool, done: ((Bool) -> Void)? = nil) {
        watch()
        switch PHPhotoLibrary.authorizationStatus(for: .addOnly) {
        case .notDetermined:
            if quiet { done?(false); return }
            PHPhotoLibrary.requestAuthorization(for: .addOnly) { _ in
                DispatchQueue.main.async {
                    if PHPhotoLibrary.authorizationStatus(for: .addOnly) == .notDetermined { return }
                    store(file, quiet: false, done: done)
                }
            }
        case .authorized, .limited:
            let name = file.lastPathComponent
            guard !busy.contains(name), FileManager.default.fileExists(atPath: file.path) else { return }
            busy.insert(name)
            PHPhotoLibrary.shared().performChanges({
                PHAssetCreationRequest.forAsset().addResource(with: isVideo(file) ? .video : .photo, fileURL: file, options: nil)
            }, completionHandler: { ok, error in
                DispatchQueue.main.async {
                    busy.remove(name)
                    if ok {
                        try? FileManager.default.removeItem(at: file)
                        if !quiet { JoyOutside.say(isVideo(file) ? "Video saved to your Photos. 🎬" : "Saved to your Photos. 📸") }
                    } else if !quiet {
                        blocked(file, why: "Photos would not take it" + (error.map { " (\($0.localizedDescription))" } ?? "") + ". It is safe inside Joy, and I will try again next time you open Joy.")
                    }
                    done?(ok)
                }
            })
        default:
            if !quiet {
                blocked(file, why: "Joy is not allowed to add to your Photos. Turn on Photos for Joy in Settings and I will save it the moment you come back. It is safe inside Joy until then.")
            }
            done?(false)
        }
    }

    /// Shown every time a save is blocked.
    private static func blocked(_ file: URL, why: String) {
        guard let top = IOSPlatform.topController() else { return }
        let a = UIAlertController(title: isVideo(file) ? "This video is not in your Photos yet" : "This photo is not in your Photos yet", message: why, preferredStyle: .alert)
        a.addAction(UIAlertAction(title: "Open Settings", style: .default) { _ in openSettings() })
        a.addAction(UIAlertAction(title: "Send or save another way", style: .default) { _ in
            guard let top = IOSPlatform.topController() else { return }
            let vc = UIActivityViewController(activityItems: [file], applicationActivities: nil)
            vc.popoverPresentationController?.sourceView = top.view
            top.present(vc, animated: true)
        })
        a.addAction(UIAlertAction(title: "Not now", style: .cancel))
        top.present(a, animated: true)
    }

    /// Everything that was waiting goes to Photos once Joy is allowed.
    private static func moveWaiting() {
        let s = PHPhotoLibrary.authorizationStatus(for: .addOnly)
        guard s == .authorized || s == .limited,
              let files = try? FileManager.default.contentsOfDirectory(at: waiting, includingPropertiesForKeys: nil) else { return }
        let todo = files.filter { !busy.contains($0.lastPathComponent) && !$0.lastPathComponent.hasPrefix(".") }
        guard !todo.isEmpty else { return }
        var left = todo.count, saved = 0
        for f in todo {
            store(f, quiet: true) { ok in
                if ok { saved += 1 }
                left -= 1
                if left == 0, saved > 0 {
                    JoyOutside.say(saved == 1 ? "The one that was waiting is in your Photos now. 📸" : "The \(saved) that were waiting are in your Photos now. 📸")
                }
            }
        }
    }

    static func openSettings() {
        if let u = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(u) }
    }

    /// "The camera is turned off for Joy" and the like, with the way to
    /// Settings. iOS never asks twice, so Joy shows this on every try.
    static func turnedOff(_ title: String, _ message: String) {
        DispatchQueue.main.async {
            guard let top = IOSPlatform.topController() else { return }
            let a = UIAlertController(title: title, message: message, preferredStyle: .alert)
            a.addAction(UIAlertAction(title: "Open Settings", style: .default) { _ in openSettings() })
            a.addAction(UIAlertAction(title: "Not now", style: .cancel))
            top.present(a, animated: true)
        }
    }
}
