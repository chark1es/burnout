import Foundation
import SwiftUI
import WidgetKit

private struct Snapshot: Decodable {
    struct Streak: Decodable {
        let n: Int
        let done: Bool
    }
    let v: Int
    let days: [String: Int]
    let streak_by_day: [String: Streak]
    let week_start: String

    static func load() -> Snapshot? {
        guard let raw = UserDefaults(suiteName: "group.dev.spwnd.burnout")?
                  .string(forKey: "widget_snapshot"),
              let value = try? JSONDecoder().decode(Self.self, from: Data(raw.utf8)),
              value.v == 1 else { return nil }
        return value
    }
}

private struct Entry: TimelineEntry {
    let date: Date
    let snapshot: Snapshot?
}

private struct StreakProvider: TimelineProvider {
    func placeholder(in context: Context) -> Entry { Entry(date: Date(), snapshot: nil) }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(Entry(date: Date(), snapshot: context.isPreview ? nil : Snapshot.load()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        let snapshot = Snapshot.load()
        let calendar = Calendar.current
        let now = Date()
        var entries = [Entry(date: now, snapshot: snapshot)]
        // Date intervals follow local calendar boundaries even across daylight saving changes.
        var date = now
        for _ in 1...15 {
            guard let midnight = calendar.dateInterval(of: .day, for: date)?.end else { break }
            entries.append(Entry(date: midnight, snapshot: snapshot))
            date = midnight
        }
        completion(Timeline(entries: entries, policy: .atEnd))
    }
}

private enum Ink {
    static let chalk = Color(red: 236/255, green: 238/255, blue: 232/255)
    static let iron = Color(red: 26/255, green: 28/255, blue: 34/255)
    static let levels = [
        Color(red: 223/255, green: 226/255, blue: 218/255),
        Color(red: 230/255, green: 199/255, blue: 103/255),
        Color(red: 212/255, green: 135/255, blue: 58/255),
        Color(red: 162/255, green: 59/255, blue: 99/255),
        Color(red: 52/255, green: 53/255, blue: 138/255)
    ]
}

private struct StreakView: View {
    @Environment(\.widgetFamily) var family
    let entry: Entry
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .autoupdatingCurrent
        return calendar
    }

    private func key(_ day: Date) -> String {
        let parts = calendar.dateComponents([.year, .month, .day], from: day)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    private var streak: Snapshot.Streak {
        entry.snapshot?.streak_by_day[key(entry.date)] ?? Snapshot.Streak(n: 0, done: false)
    }

    private var empty: Bool { entry.snapshot?.days.isEmpty ?? true }

    private var graph: some View {
        let first = entry.snapshot?.week_start == "sunday" ? 1 : 2
        let row = (calendar.component(.weekday, from: entry.date) - first + 7) % 7
        return HStack(spacing: 3) {
            ForEach(0..<12, id: \.self) { column in
                VStack(spacing: 3) {
                    ForEach(0..<7, id: \.self) { index in
                        let offset = 7 * (column - 11) + index - row
                        let date = calendar.date(byAdding: .day, value: offset, to: entry.date) ?? entry.date
                        let level = entry.snapshot?.days[key(date)] ?? 0
                        Rectangle()
                            .fill(offset > 0 ? Color.clear : Ink.levels[min(4, max(0, level))])
                            .aspectRatio(1, contentMode: .fit)
                            .overlay(Rectangle().stroke(Ink.iron, lineWidth: offset == 0 ? 1 : 0))
                    }
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Sets over 12 weeks. Open Burnout for each day.")
    }

    private var home: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Burnout").font(.caption.bold())
                Spacer(minLength: 2)
                Text(String(streak.n))
                    .font(.system(size: 48, weight: .black)).monospacedDigit()
                    .lineLimit(1).minimumScaleFactor(0.45)
                Text("day streak")
                    .font(.subheadline.bold())
                Spacer(minLength: 2)
                Text(empty ? "Tap to log your first set" : (streak.done ? "Done today" : "Log a set"))
                    .font(.caption).lineLimit(2).minimumScaleFactor(0.75)
            }
            .frame(maxWidth: family == .systemMedium ? 105 : .infinity, alignment: .leading)
            if family == .systemMedium { graph }
        }
        .foregroundColor(Ink.iron)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }

    @ViewBuilder private var content: some View {
        if family == .systemSmall || family == .systemMedium {
            home
        } else {
            VStack(alignment: .leading) {
                Text("Burnout").font(.caption.bold())
                Text(empty ? "Log your first set" : "\(streak.n)-day streak")
                    .font(.headline).lineLimit(1).minimumScaleFactor(0.6)
            }
        }
    }

    @ViewBuilder var body: some View {
        if #available(iOS 17, *) {
            content.containerBackground(for: .widget) {
                if family == .systemSmall || family == .systemMedium { Ink.chalk }
            }
        } else if family == .systemSmall || family == .systemMedium {
            content.padding(14).background(Ink.chalk)
        } else {
            content
        }
    }
}

@main
struct StreakWidget: Widget {
    private var families: [WidgetFamily] {
        if #available(iOS 16, *) { return [.systemSmall, .systemMedium, .accessoryRectangular] }
        return [.systemSmall, .systemMedium]
    }

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "dev.spwnd.burnout.widget", provider: StreakProvider()) { entry in
            // WidgetKit's default tap opens the containing app at its normal entry point.
            StreakView(entry: entry).privacySensitive()
        }
        .configurationDisplayName("Workout streak")
        .description("See your streak and recent sets. Tap to open Burnout.")
        .supportedFamilies(families)
    }
}
