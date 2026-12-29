// swift-tools-version:5.7
import PackageDescription

let package = Package(
    name: "tauri-plugin-burnout",
    platforms: [.iOS(.v15)],
    products: [
        .library(name: "tauri-plugin-burnout", type: .static, targets: ["tauri-plugin-burnout"])
    ],
    dependencies: [.package(name: "Tauri", path: "../.tauri/tauri-api")],
    targets: [
        .target(name: "tauri-plugin-burnout", dependencies: [.byName(name: "Tauri")],
                path: "Sources")
    ]
)
