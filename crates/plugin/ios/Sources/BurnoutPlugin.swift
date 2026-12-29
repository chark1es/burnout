import HealthKit
import Tauri
import UIKit
import UserNotifications
import WidgetKit

private struct Snapshot: Decodable { let snapshot: String }
private struct Feedback: Decodable { let kind: String }
private struct Reminder: Decodable {
    let atMs: Int64
    let title: String
    let body: String
}

@objc(BurnoutPlugin)
final class BurnoutPlugin: Plugin {
    let health = HKHealthStore.isHealthDataAvailable() ? HKHealthStore() : nil
    @MainActor lazy var sheets = FileSheets()
    private let notifications = UNUserNotificationCenter.current()
    private let restID = "dev.spwnd.burnout.rest"
    private var revision = UUID()

    override init() {
        super.init()
        // Workouts stay in the encrypted system backup so a new phone keeps the history.
        // Downloaded interface bundles can be fetched again, so they are left out.
        do {
            let files = FileManager.default
            var updates = try files.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                        appropriateFor: nil, create: true)
                .appendingPathComponent("dev.spwnd.burnout/ota", isDirectory: true)
            try files.createDirectory(at: updates, withIntermediateDirectories: true)
            var attributes = URLResourceValues()
            attributes.isExcludedFromBackup = true
            try updates.setResourceValues(attributes)
        } catch {
            NSLog("Could not exclude downloaded updates from backup.")
        }
    }

    // Tauri sends Objective-C messages by name. Keep every entry point in the
    // class so linking its initializer also pulls in the entire method table.
    @objc func healthStatus(_ invoke: Invoke) {
        reportHealthStatus(invoke)
    }

    @objc func healthRequest(_ invoke: Invoke) {
        requestHealthAccess(invoke)
    }

    @objc func healthRead(_ invoke: Invoke) {
        readHealthData(invoke)
    }

    @objc func healthOpenSettings(_ invoke: Invoke) {
        DispatchQueue.main.async {
            guard let url = URL(string: UIApplication.openSettingsURLString) else {
                return invoke.reject("Settings unavailable.")
            }
            UIApplication.shared.open(url) { opened in
                if opened { invoke.resolve() } else { invoke.reject("Could not open Settings.") }
            }
        }
    }

    @objc func widgetUpdate(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(Snapshot.self)
        guard let defaults = UserDefaults(suiteName: "group.dev.spwnd.burnout") else {
            return invoke.reject("Widget storage unavailable.")
        }
        defaults.set(args.snapshot, forKey: "widget_snapshot")
        DispatchQueue.main.async {
            WidgetCenter.shared.reloadTimelines(ofKind: "dev.spwnd.burnout.widget")
            invoke.resolve()
        }
    }

    // A second set or cancellation can arrive while the permission sheet is open.
    private func clearRest() {
        revision = UUID()
        notifications.removePendingNotificationRequests(withIdentifiers: [restID])
        notifications.removeDeliveredNotifications(withIdentifiers: [restID])
    }

    @objc func timerSchedule(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(Reminder.self)
        DispatchQueue.main.async {
            self.clearRest()
            let token = self.revision
            self.notifications.requestAuthorization(options: [.alert, .sound]) { allowed, _ in
                DispatchQueue.main.async {
                    let delay = Double(args.atMs) / 1000 - Date().timeIntervalSince1970
                    guard self.revision == token, allowed, delay > 0 else {
                        return invoke.resolve(["scheduled": false])
                    }
                    let content = UNMutableNotificationContent()
                    content.title = args.title
                    content.body = args.body
                    content.sound = .default
                    let trigger = UNTimeIntervalNotificationTrigger(timeInterval: delay, repeats: false)
                    let request = UNNotificationRequest(identifier: self.restID, content: content, trigger: trigger)
                    self.notifications.add(request) { error in
                        invoke.resolve(["scheduled": error == nil])
                    }
                }
            }
        }
    }

    @objc func timerCancel(_ invoke: Invoke) {
        DispatchQueue.main.async {
            self.clearRest()
            invoke.resolve()
        }
    }

    @objc func shareFile(_ invoke: Invoke) throws {
        try prepareExport(invoke)
    }

    @objc func pickFile(_ invoke: Invoke) {
        DispatchQueue.main.async { self.sheets.pick(invoke) }
    }

    @objc func haptic(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(Feedback.self)
        DispatchQueue.main.async {
            switch args.kind {
            case "tap": UIImpactFeedbackGenerator(style: .light).impactOccurred()
            case "success": UINotificationFeedbackGenerator().notificationOccurred(.success)
            case "warning": UINotificationFeedbackGenerator().notificationOccurred(.warning)
            default: return invoke.reject("Unknown feedback kind.")
            }
            invoke.resolve()
        }
    }
}

@_cdecl("init_plugin_burnout")
public func initPlugin() -> Plugin { BurnoutPlugin() }
