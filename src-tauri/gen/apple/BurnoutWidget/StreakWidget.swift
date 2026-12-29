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

    static func preview(at date: Date) -> Snapshot {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .autoupdatingCurrent
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = "yyyy-MM-dd"
        var days: [String: Int] = [:]
        for age in 0..<84 where age < 7 || (age > 8 && age * 5 % 13 < 6) {
            if let day = calendar.date(byAdding: .day, value: -age, to: date) {
                days[formatter.string(from: day)] = age % 4 + 1
            }
        }
        return Snapshot(v: 1, days: days,
                        streak_by_day: [formatter.string(from: date): Streak(n: 7, done: true)],
                        week_start: "monday")
    }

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
    func placeholder(in context: Context) -> Entry {
        let now = Date()
        return Entry(date: now, snapshot: Snapshot.preview(at: now))
    }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(context.isPreview ? placeholder(in: context) : Entry(date: Date(), snapshot: Snapshot.load()))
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

private struct Palette {
    let dark: Bool
    private func color(_ light: Int, _ night: Int) -> Color {
        let rgb = dark ? night : light
        return Color(red: Double(rgb >> 16) / 255, green: Double(rgb >> 8 & 255) / 255,
                     blue: Double(rgb & 255) / 255)
    }
    var ground: Color { color(0xFBF8F8, 0x16070B) }
    var ink: Color { color(0x2A0A13, 0xFBEFF1) }
    var secondary: Color { color(0x75535C, 0xC09AA4) }
    var levels: [Color] {
        [color(0xF1EAEB, 0x26121A), color(0xF9CCD4, 0x4F1524),
         color(0xF08CA0, 0x8F1D38), color(0xD81B45, 0xDB2D53), color(0x7A0A26, 0xFF8DA3)]
    }
}

private struct StreakView: View {
    @Environment(\.widgetFamily) var family
    @Environment(\.colorScheme) var scheme
    private var palette: Palette { Palette(dark: scheme == .dark) }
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
                        RoundedRectangle(cornerRadius: 3, style: .continuous)
                            .fill(offset > 0 ? Color.clear : palette.levels[min(4, max(0, level))])
                            .aspectRatio(1, contentMode: .fit)
                            .overlay(RoundedRectangle(cornerRadius: 3, style: .continuous).stroke(palette.ink, lineWidth: offset == 0 ? 1 : 0))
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
                    .font(.custom("Gabarito-ExtraBold", fixedSize: 54))
                    .lineLimit(1).minimumScaleFactor(0.45)
                Text("day streak")
                    .font(.subheadline.bold())
                Spacer(minLength: 2)
                Text(empty ? "Tap to log your first set" : (streak.done ? "Done today" : "Log a set"))
                    .font(.caption).foregroundColor(palette.secondary).lineLimit(2).minimumScaleFactor(0.75)
            }
            .frame(maxWidth: family == .systemMedium ? 105 : .infinity, alignment: .leading)
            if family == .systemMedium { graph }
        }
        .foregroundColor(palette.ink)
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
                if family == .systemSmall || family == .systemMedium { palette.ground }
            }
        } else if family == .systemSmall || family == .systemMedium {
            content.padding(14).background(palette.ground)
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
