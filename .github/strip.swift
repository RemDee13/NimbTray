// Where the other windows of Stage Manager are, for displays of several sizes.
import AppKit

func look(_ name: String) {
    let screen = NSScreen.main!
    print("display \(name): \(screen.frame.size), free \(screen.visibleFrame), scale \(screen.backingScaleFactor)")
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    for window in all {
        let owner = window[kCGWindowOwnerName as String] as? String ?? ""
        let layer = window[kCGWindowLayer as String] as? Int ?? 0
        let place = CGRect(dictionaryRepresentation: window[kCGWindowBounds as String] as! CFDictionary)!
        if owner == "WindowManager" || (layer == 0 && place.width > 20) {
            print("  \(owner), layer \(layer): x \(place.minX) to \(place.maxX), y \(place.minY) to \(place.maxY)")
        }
    }
}

_ = NSApplication.shared
look("at first")
let display = CGMainDisplayID()
let modes = CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] ?? []
print("sizes: \(modes.map { "\($0.width)x\($0.height)" })")
for wanted in [1280, 1512, 1710, 1920, 2560] {
    // Lasts as long as this program.
    guard let mode = modes.min(by: { abs($0.width - wanted) < abs($1.width - wanted) }), mode.width > wanted - 80,
        mode.width < wanted + 80, CGDisplaySetDisplayMode(display, mode, nil) == .success
    else { continue }
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 5))
    look("\(mode.width)x\(mode.height)")
}
