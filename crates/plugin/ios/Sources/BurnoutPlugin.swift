import HealthKit
import Tauri
import UIKit
import UserNotifications
import WidgetKit
import WebKit

private struct Credential: Codable { let token: String? }

private struct Snapshot: Decodable { let snapshot: String }
private struct PlaceRequest: Decodable { let ask: Bool? }
private struct Feedback: Decodable { let kind: String }
private struct Reminder: Decodable {
    let atMs: Int64
    let title: String
    let body: String
    let sound: Bool?
}

// Keep the web view's prefers-color-scheme tied to the phone even when
// the current screen asks the root controller for contrasting status icons.
private final class SystemAppearance: UIView {
    weak var page: WKWebView?

    override func didMoveToWindow() {
        super.didMoveToWindow()
        page?.overrideUserInterfaceStyle = traitCollection.userInterfaceStyle
    }

    override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        page?.overrideUserInterfaceStyle = traitCollection.userInterfaceStyle
    }
}

@objc(BurnoutPlugin)
final class BurnoutPlugin: Plugin {
    // Tauri invokes commands on its serial IPC queue. Initialize HealthKit there
    // and isolate blocking Keychain calls so they don't delay other commands.
    lazy var health = HKHealthStore.isHealthDataAvailable() ? HKHealthStore() : nil
    private let credentials = DispatchQueue(label: "dev.spwnd.burnout.keychain", qos: .userInitiated)
    @MainActor lazy var sheets = FileSheets()
    // Main queue only, like the sheets.
    lazy var place = Place()
    private let notifications = UNUserNotificationCenter.current()
    private let restID = "dev.spwnd.burnout.rest"
    private var revision = UUID()

    override init() {
        super.init()
        DispatchQueue.global(qos: .utility).async { Self.excludeUpdatesFromBackup() }
    }

    private static func excludeUpdatesFromBackup() {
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

    private var offsetObservation: NSKeyValueObservation?
    private var themeObservation: NSKeyValueObservation?

    override func load(webview: WKWebView) {
        DispatchQueue.main.async {
            webview.allowsBackForwardNavigationGestures = false
            let scroll = webview.scrollView
            scroll.bounces = false
            scroll.isScrollEnabled = false
            scroll.contentInsetAdjustmentBehavior = .never
            scroll.automaticallyAdjustsScrollIndicatorInsets = false
            // WebKit can still pan the root programmatically to reveal a
            // focused field. The page handles this inside its own scroll areas.
            self.offsetObservation = scroll.observe(\.contentOffset, options: [.new]) { view, _ in
                if view.zoomScale == 1 && view.contentOffset != .zero {
                    view.setContentOffset(.zero, animated: false)
                }
            }
            webview.backgroundColor = UIColor(named: "Ground")
            webview.isOpaque = false
            let appearance = SystemAppearance(frame: .zero)
            appearance.page = webview
            self.themeObservation = webview.observe(\.themeColor, options: [.initial, .new]) { view, _ in
                // The orange panel needs white icons even in the light theme.
                // The UI updates theme-color after setting both data attributes.
                let script = "[document.documentElement.dataset.bars, document.documentElement.dataset.theme]"
                view.evaluateJavaScript(script) { [weak view] result, _ in
                    guard let tones = result as? [String], tones.count == 2,
                          let view, let window = view.window else { return }
                    if appearance.superview !== window { window.insertSubview(appearance, at: 0) }
                    let theme = UITraitCollection(userInterfaceStyle: tones[1] == "dark" ? .dark : .light)
                    let ground = UIColor(named: "Ground")?.resolvedColor(with: theme)
                    window.backgroundColor = ground
                    view.backgroundColor = ground
                    window.rootViewController?.overrideUserInterfaceStyle = tones[0] == "dark" ? .dark : .light
                }
            }
        }
    }

    // No WebView ACL grants for these commands. Only non-contextual calls
    // from the host may read/write credentials or clear the widget container.
    @objc func readToken(_ invoke: Invoke) {
        guard !invoke.isContextual else { return invoke.reject("Unavailable.") }
        credentials.async {
            do { invoke.resolve(Credential(token: try Session.read())) }
            catch { invoke.reject("Could not read the session.") }
        }
    }

    @objc func storeToken(_ invoke: Invoke) {
        guard !invoke.isContextual else { return invoke.reject("Unavailable.") }
        credentials.async {
            do {
                let args = try invoke.parseArgs(Credential.self)
                try Session.write(args.token)
                invoke.resolve()
            } catch { invoke.reject("Could not save the session.") }
        }
    }

    @objc func clearDeviceData(_ invoke: Invoke) {
        guard !invoke.isContextual else { return invoke.reject("Unavailable.") }
        guard let defaults = UserDefaults(suiteName: "group.dev.spwnd.burnout") else {
            return invoke.reject("Widget storage unavailable.")
        }
        defaults.removeObject(forKey: "widget_snapshot")
        let files = FileManager.default
        let exports = files.temporaryDirectory.appendingPathComponent("burnout-exports")
        let cleared: Bool
        do {
            if files.fileExists(atPath: exports.path) { try files.removeItem(at: exports) }
            cleared = true
        } catch { cleared = false }
        DispatchQueue.main.async {
            self.clearRest()
            WidgetCenter.shared.reloadTimelines(ofKind: "dev.spwnd.burnout.widget")
            if cleared { invoke.resolve() } else { invoke.reject("Could not clear exports.") }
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

    @objc func locationRead(_ invoke: Invoke) {
        let ask = (try? invoke.parseArgs(PlaceRequest.self))?.ask ?? false
        DispatchQueue.main.async { self.place.read(invoke, ask: ask) }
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
                    if args.sound ?? true { content.sound = .default }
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
