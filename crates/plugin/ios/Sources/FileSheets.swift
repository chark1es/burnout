import Tauri
import UIKit
import UniformTypeIdentifiers

private struct Export: Decodable {
    let filename: String
    let contents: String
}

extension BurnoutPlugin {
    func prepareExport(_ invoke: Invoke) throws {
        let file = try invoke.parseArgs(Export.self)
        guard !file.filename.isEmpty, file.filename.hasSuffix(".json"),
              !file.filename.contains("/"), !file.filename.contains("\0") else {
            return invoke.reject("Invalid export name.")
        }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("burnout-exports").appendingPathComponent(UUID().uuidString)
        let url = dir.appendingPathComponent(file.filename)
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try file.contents.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            try? FileManager.default.removeItem(at: dir)
            return invoke.reject("Could not prepare your export.")
        }
        DispatchQueue.main.async { self.sheets.share(url, invoke) }
    }
}

private struct Picked: Encodable { var contents: String? }

// One sheet per plugin. Selection, cancellation and swipe dismissal compete for
// the same reply. All delegate state is accessed on the main queue.
@MainActor final class FileSheets: NSObject, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
    private var sheet: UIViewController?
    private var pending: Invoke?
    private var exportDirectory: URL?

    private func removeExport(_ directory: URL) {
        DispatchQueue.global(qos: .utility).async {
            try? FileManager.default.removeItem(at: directory)
        }
    }

    private func complete(_ controller: UIViewController, error: String? = nil,
                          shared: Bool = false, selection: URL? = nil) {
        guard controller === sheet, let reply = pending else { return }
        pending = nil
        sheet = nil
        if let dir = exportDirectory {
            exportDirectory = nil
            removeExport(dir)
        }
        if let error { return reply.reject(error) }
        if controller is UIActivityViewController { return reply.resolve(["shared": shared]) }
        guard let selection else { return reply.resolve(Picked()) }
        DispatchQueue.global(qos: .userInitiated).async {
            DocumentRead(reply).start(selection)
        }
    }

    private func present(_ controller: UIViewController, _ invoke: Invoke, directory: URL? = nil) {
        guard pending == nil, let parent = invoke.presentingViewController(),
              parent.viewIfLoaded?.window != nil, parent.presentedViewController == nil,
              !parent.isBeingDismissed else {
            if let directory { removeExport(directory) }
            return invoke.reject("Close the current sheet and try again.")
        }
        sheet = controller
        pending = invoke
        exportDirectory = directory
        if let popover = controller.popoverPresentationController {
            popover.sourceView = parent.view
            popover.sourceRect = CGRect(x: parent.view.bounds.midX, y: parent.view.bounds.midY,
                                        width: 1, height: 1)
            popover.permittedArrowDirections = []
        }
        parent.present(controller, animated: true)
        controller.presentationController?.delegate = self
        if controller.presentingViewController == nil {
            complete(controller, error: "Could not open the sheet.")
        }
    }

    func share(_ url: URL, _ invoke: Invoke) {
        let activity = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        activity.completionWithItemsHandler = { [weak self, weak activity] _, shared, _, error in
            DispatchQueue.main.async {
                guard let activity else { return }
                self?.complete(activity, error: error == nil ? nil : "Could not share your export.",
                               shared: shared)
            }
        }
        present(activity, invoke, directory: url.deletingLastPathComponent())
    }

    func pick(_ invoke: Invoke) {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.json, .plainText], asCopy: false)
        picker.delegate = self
        picker.allowsMultipleSelection = false
        present(picker, invoke)
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        complete(controller, selection: urls.first)
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        complete(controller)
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        complete(presentationController.presentedViewController)
    }
}

private final class DocumentRead {
    // Serialize cancellation and the potentially large JSON reply off the UI thread.
    private let completion = DispatchQueue(label: "dev.spwnd.burnout.import", qos: .userInitiated)
    private var pending: Invoke?
    private let coordinator = NSFileCoordinator(filePresenter: nil)
    private static let limit = 20 * 1024 * 1024

    init(_ invoke: Invoke) { pending = invoke }

    func start(_ url: URL) {
        completion.asyncAfter(deadline: .now() + 60) { [weak self] in
            guard let self, let invoke = self.pending else { return }
            self.pending = nil
            self.coordinator.cancel()
            invoke.reject("The file provider took too long.")
        }
        DispatchQueue.global(qos: .userInitiated).async {
            let contents = self.read(url)
            self.completion.async {
                guard let invoke = self.pending else { return }
                self.pending = nil
                guard let contents else {
                    return invoke.reject("Choose a readable UTF-8 export no larger than 20 MB.")
                }
                invoke.resolve(Picked(contents: contents))
            }
        }
    }

    private func read(_ url: URL) -> String? {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        var error: NSError?
        var result: String?
        coordinator.coordinate(readingItemAt: url, options: [], error: &error) { local in
            do {
                let handle = try FileHandle(forReadingFrom: local)
                defer { try? handle.close() }
                var data = Data()
                while let chunk = try handle.read(upToCount: min(65536, Self.limit + 1 - data.count)),
                      !chunk.isEmpty {
                    data.append(chunk)
                    guard data.count <= Self.limit else { return }
                }
                result = String(data: data, encoding: .utf8)
            } catch { return }
        }
        return error == nil ? result : nil
    }
}
