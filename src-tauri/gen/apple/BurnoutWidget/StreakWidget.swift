import Foundation
import SwiftUI
import WidgetKit

private struct Snapshot: Decodable {
    struct Streak: Decodable {
        let n: Int
        let done: Bool
        let due: Bool?

        var status: String {
            if n <= 0 { return "Tap to log a set" }
            if done { return "Done today" }
            return (due ?? true) ? "Log a set today" : "Resting is fine"
        }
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
                        streak_by_day: [formatter.string(from: date): Streak(n: 7, done: true, due: false)],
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
    var panel: Color { color(0xD43E08, 0xC23A08) }
    var glow: Color { color(0xFFC46B, 0xF2A04A) }
    var glow2: Color { color(0xF98237, 0xE0641F) }
    func cell(_ level: Int) -> Color {
        Color.white.opacity([0.15, 0.36, 0.58, 0.80, 1.0][min(4, max(0, level))])
    }
}

private struct EmberPanel: View {
    let palette: Palette

    var body: some View {
        GeometryReader { frame in
            // Match the web panel's elliptical radial gradient at any widget size.
            let radius = max(1, frame.size.height * 0.55)
            let gradient = Gradient(stops: [
                .init(color: palette.glow, location: 0),
                .init(color: palette.glow2, location: 0.42),
                .init(color: palette.panel, location: 0.82),
                .init(color: palette.panel, location: 1)
            ])
            RadialGradient(gradient: gradient, center: UnitPoint(x: 0.5, y: 1.18),
                           startRadius: 0, endRadius: radius)
                .scaleEffect(x: frame.size.width * 0.85 / radius, y: 1)
                .background(palette.panel)
                .clipped()
        }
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
        entry.snapshot?.streak_by_day[key(entry.date)] ?? Snapshot.Streak(n: 0, done: false, due: false)
    }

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
                            .fill(offset > 0 ? Color.clear : palette.cell(level))
                            .aspectRatio(1, contentMode: .fit)
                            .overlay(RoundedRectangle(cornerRadius: 3, style: .continuous).stroke(offset == 0 ? Color.white : Color.clear, lineWidth: 1.5))
                    }
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Sets over 12 weeks. Open Burnout for each day.")
    }

    private var home: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(String(streak.n))
                    .font(.custom("HostGrotesk-SemiBold", fixedSize: 64))
                    .tracking(-3)
                    .lineLimit(1).minimumScaleFactor(0.35)
                Text("Day streak")
                    .font(.custom("HostGrotesk-SemiBold", fixedSize: 17))
                    .lineLimit(1).minimumScaleFactor(0.8)
                Text(streak.status)
                    .font(.custom("HostGrotesk-Text", fixedSize: 13))
                    .opacity(0.9).lineLimit(1).minimumScaleFactor(0.75)
            }
            .frame(maxWidth: family == .systemMedium ? 105 : .infinity, alignment: .leading)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(streak.n) day streak. \(streak.status).")
            if family == .systemMedium { graph }
        }
        .foregroundColor(.white)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }

    @ViewBuilder private var content: some View {
        if family == .systemSmall || family == .systemMedium {
            home
        } else {
            let title = streak.n > 0 ? "\(streak.n)-day streak" : "Burnout"
            let message = streak.n > 0 ? streak.status : "Log your first set"
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.custom("HostGrotesk-SemiBold", size: 17, relativeTo: .headline))
                Text(message).font(.custom("HostGrotesk-Text", size: 13, relativeTo: .caption))
            }
            .lineLimit(1).minimumScaleFactor(0.6)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(title). \(message).")
        }
    }

    @ViewBuilder var body: some View {
        if #available(iOS 17, *) {
            content.containerBackground(for: .widget) {
                if family == .systemSmall || family == .systemMedium { EmberPanel(palette: palette) }
            }
        } else if family == .systemSmall || family == .systemMedium {
            content.padding(14).background(EmberPanel(palette: palette))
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
