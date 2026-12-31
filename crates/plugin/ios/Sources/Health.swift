import Foundation
import HealthKit
import Tauri

private struct Window: Decodable {
    let startMs: Int64
    let endMs: Int64
}

private struct Reading: Encodable {
    struct Point: Encodable {
        let t: Int64
        let bpm: Double
    }
    var avgHeartRate: Double?
    var minHeartRate: Double?
    var maxHeartRate: Double?
    var activeCalories: Double?
    var workoutMinutes: Double?
    var restingHeartRate: Double?
    var steps: Double?
    var samples: [Point] = []
}

extension BurnoutPlugin {
    private var readTypes: Set<HKObjectType> {
        var types: Set<HKObjectType> = [HKObjectType.workoutType()]
        for id: HKQuantityTypeIdentifier in [.heartRate, .restingHeartRate, .activeEnergyBurned, .stepCount] {
            if let type = HKObjectType.quantityType(forIdentifier: id) { types.insert(type) }
        }
        return types
    }

    // Request status describes the need for a prompt. HealthKit hides read decisions.
    func reportHealthStatus(_ invoke: Invoke) {
        guard let health else {
            return invoke.resolve(["status": "unavailable"])
        }
        health.getRequestStatusForAuthorization(toShare: [], read: readTypes) { status, error in
            let value = error != nil || status == .unknown ? "unavailable"
                : (status == .shouldRequest ? "not_asked" : "asked")
            invoke.resolve(["status": value])
        }
    }

    func requestHealthAccess(_ invoke: Invoke) {
        guard let health else {
            return invoke.resolve(["status": "unavailable"])
        }
        health.requestAuthorization(toShare: [], read: readTypes) { completed, _ in
            invoke.resolve(["status": completed ? "asked" : "unavailable"])
        }
    }

    func readHealthData(_ invoke: Invoke) {
        guard let health,
              let args = try? invoke.parseArgs(Window.self),
              args.startMs >= 0, args.endMs > args.startMs,
              args.endMs - args.startMs <= 7 * 86_400_000,
              args.endMs <= 253_402_300_799_999 else {
            return invoke.resolve(Reading())
        }
        let start = Date(timeIntervalSince1970: Double(args.startMs) / 1000)
        let end = Date(timeIntervalSince1970: Double(args.endMs) / 1000)
        HealthQueries(health, invoke).start(from: start, to: end)
    }
}

// Only the query queue mutates the result. A locked store, a missing type or a failed
// query leaves its own fields absent. The deadline also covers a nonresponding store.
private final class HealthQueries {
    private let queue = DispatchQueue(label: "dev.spwnd.burnout.health", qos: .userInitiated)
    private let store: HKHealthStore
    private var reply: Invoke?
    private var result = Reading()
    private var queries: [HKQuery] = []
    private var pending = 0

    init(_ store: HKHealthStore, _ invoke: Invoke) {
        self.store = store
        reply = invoke
    }

    private func finish() {
        guard let invoke = reply else { return }
        reply = nil
        if pending > 0 { queries.forEach { store.stop($0) } }
        queries.removeAll()
        invoke.resolve(result)
    }

    private func receive(_ update: @escaping (inout Reading) -> Void) {
        queue.async {
            guard self.reply != nil else { return }
            update(&self.result)
            self.pending -= 1
            if self.pending == 0 { self.finish() }
        }
    }

    func start(from start: Date, to end: Date) {
        queue.async { self.read(from: start, to: end) }
    }

    private func read(from start: Date, to end: Date) {
        let predicate = HKQuery.predicateForSamples(withStart: start, end: end, options: .strictStartDate)
        let bpm = HKUnit.count().unitDivided(by: .minute())
        let order = [NSSortDescriptor(key: HKSampleSortIdentifierStartDate, ascending: true)]
        if let heart = HKObjectType.quantityType(forIdentifier: .heartRate) {
            queries.append(HKStatisticsQuery(quantityType: heart, quantitySamplePredicate: predicate,
                options: [.discreteAverage, .discreteMin, .discreteMax]) { [weak self] _, stats, error in
                self?.receive {
                    guard error == nil else { return }
                    $0.avgHeartRate = stats?.averageQuantity()?.doubleValue(for: bpm)
                    $0.minHeartRate = stats?.minimumQuantity()?.doubleValue(for: bpm)
                    $0.maxHeartRate = stats?.maximumQuantity()?.doubleValue(for: bpm)
                }
            })
            queries.append(HKSampleQuery(sampleType: heart, predicate: predicate, limit: 10000,
                                         sortDescriptors: order) { [weak self] _, samples, error in
                var points: [Reading.Point] = []
                if error == nil, let rows = samples as? [HKQuantitySample] {
                    let count = min(120, rows.count)
                    points = (0..<count).map { i in
                        let row = rows[i * (rows.count - 1) / max(1, count - 1)]
                        return Reading.Point(t: Int64(row.startDate.timeIntervalSince1970 * 1000),
                                             bpm: row.quantity.doubleValue(for: bpm))
                    }
                }
                let values = points
                self?.receive { $0.samples = values }
            })
        }
        if let energy = HKObjectType.quantityType(forIdentifier: .activeEnergyBurned) {
            queries.append(HKStatisticsQuery(quantityType: energy, quantitySamplePredicate: predicate,
                options: .cumulativeSum) { [weak self] _, stats, error in
                self?.receive {
                    if error == nil {
                        $0.activeCalories = stats?.sumQuantity()?.doubleValue(for: .kilocalorie())
                    }
                }
            })
        }
        if let steps = HKObjectType.quantityType(forIdentifier: .stepCount) {
            queries.append(HKStatisticsQuery(quantityType: steps, quantitySamplePredicate: predicate,
                options: .cumulativeSum) { [weak self] _, stats, error in
                self?.receive {
                    if error == nil { $0.steps = stats?.sumQuantity()?.doubleValue(for: .count()) }
                }
            })
        }
        if let resting = HKObjectType.quantityType(forIdentifier: .restingHeartRate) {
            queries.append(HKStatisticsQuery(quantityType: resting, quantitySamplePredicate: predicate,
                options: .discreteAverage) { [weak self] _, stats, error in
                self?.receive {
                    if error == nil { $0.restingHeartRate = stats?.averageQuantity()?.doubleValue(for: bpm) }
                }
            })
        }
        let overlap = HKQuery.predicateForSamples(withStart: start, end: end, options: [])
        queries.append(HKSampleQuery(sampleType: HKObjectType.workoutType(), predicate: overlap,
                                     limit: 256, sortDescriptors: order) { [weak self] _, samples, error in
            self?.receive { reading in
                guard error == nil, let rows = samples as? [HKWorkout], !rows.isEmpty else { return }
                reading.workoutMinutes = rows.reduce(0.0) { total, row in
                    let seconds = min(row.endDate, end).timeIntervalSince(max(row.startDate, start))
                    return total + min(row.duration, max(0, seconds))
                } / 60
            }
        })
        pending = queries.count
        queries.forEach { store.execute($0) }
        queue.asyncAfter(deadline: .now() + 10) { self.finish() }
    }
}
