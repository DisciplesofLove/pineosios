import ActivityKit
import Foundation

/// ATOM working on a job on your PC, on the lock screen and in the Dynamic Island.
struct AtomActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var status: String      // "queued", "running", "waiting", "done", "failed"
        var detail: String      // a short line: what ATOM is waiting on, or what it made
        var started: Date
    }
    var job: String             // what you asked ATOM for, shortened
}
