import CoreLocation
import Tauri

private struct Spot: Encodable {
    let status: String
    var lat: Int?
    var lon: Int?
}

/// One rough position for a meal estimate. Nothing is stored and nothing runs
/// in the background. CoreLocation calls back on the thread that made the
/// manager, so everything here must stay on the main thread.
final class Place: NSObject, CLLocationManagerDelegate {
    private let manager = CLLocationManager()
    private var waiting: [Invoke] = []
    private var turn = 0
    private var limit = 4.0

    override init() {
        super.init()
        manager.delegate = self
        manager.desiredAccuracy = kCLLocationAccuracyKilometer
    }

    func read(_ invoke: Invoke, ask: Bool) {
        // A meal waits only briefly. An estimate without a place beats a slow one.
        limit = ask ? 15 : 4
        switch manager.authorizationStatus {
        case .notDetermined:
            // Only the switch in the app may bring up the system prompt.
            guard ask else { return invoke.resolve(Spot(status: "denied")) }
            waiting.append(invoke)
            manager.requestWhenInUseAuthorization()
        case .authorizedWhenInUse, .authorizedAlways:
            waiting.append(invoke)
            locate()
        default:
            invoke.resolve(Spot(status: "denied"))
        }
    }

    private func locate() {
        if let last = manager.location, -last.timestamp.timeIntervalSinceNow < 15 * 60 {
            return finish(last)
        }
        turn += 1
        let current = turn
        manager.requestLocation()
        DispatchQueue.main.asyncAfter(deadline: .now() + limit) { [weak self] in
            guard let self, self.turn == current else { return }
            self.finish(self.manager.location)
        }
    }

    private func finish(_ location: CLLocation?) {
        turn += 1
        var spot = Spot(status: "unavailable")
        if let at = location?.coordinate, CLLocationCoordinate2DIsValid(at) {
            // Hundredths of a degree, about a kilometre. The exact position stays here.
            spot = Spot(status: "ok", lat: Int((at.latitude * 100).rounded()), lon: Int((at.longitude * 100).rounded()))
        }
        reply(spot)
    }

    private func reply(_ spot: Spot) {
        let invokes = waiting
        waiting = []
        invokes.forEach { $0.resolve(spot) }
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        // Also called once when the manager is made.
        guard !waiting.isEmpty else { return }
        switch manager.authorizationStatus {
        case .notDetermined: break
        case .authorizedWhenInUse, .authorizedAlways: locate()
        default: reply(Spot(status: "denied"))
        }
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        if !waiting.isEmpty { finish(locations.last) }
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        if !waiting.isEmpty { finish(nil) }
    }
}
