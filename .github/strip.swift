// Where the other windows of Stage Manager are, and how much room the system leaves them when its
// own menu fills the display with the window in front. For displays of several sizes.
import AppKit

func wait(_ seconds: Double) {
    RunLoop.main.run(until: Date(timeIntervalSinceNow: seconds))
}

func ask(_ script: String) -> String {
    var error: NSDictionary?
    let answer = NSAppleScript(source: script)?.executeAndReturnError(&error)
    return answer?.stringValue ?? "\(error?[NSAppleScript.errorMessage] ?? "no answer")"
}

func menu(_ item: String) {
    let answer = ask(
        "tell application \"System Events\" to tell process \"TextEdit\"\n"
            + "click menu item \"\(item)\" of menu \"Window\" of menu bar 1\nreturn \"done\"\nend tell")
    if answer != "done" { print("  \(item): \(answer)") }
    wait(2)
}

func windows(_ wanted: (String, Int) -> Bool) -> [(String, CGRect)] {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    return all.compactMap { window in
        let owner = window[kCGWindowOwnerName as String] as? String ?? ""
        let layer = window[kCGWindowLayer as String] as? Int ?? 0
        guard wanted(owner, layer) else { return nil }
        return (owner, CGRect(dictionaryRepresentation: window[kCGWindowBounds as String] as! CFDictionary)!)
    }
}

func look(_ name: String) {
    let bounds = CGDisplayBounds(CGMainDisplayID())
    let free = NSScreen.main!.visibleFrame
    print("display \(name): \(bounds.width) x \(bounds.height), free x \(free.minX) to \(free.maxX)")
    for (owner, place) in windows({ owner, layer in owner != "TextEdit" && layer == 0 }) {
        print("  \(owner): x \(place.minX) to \(place.maxX), y \(place.minY) to \(place.maxY)")
    }
    menu("Fill")
    for (_, place) in windows({ owner, layer in owner == "TextEdit" && layer == 0 }) {
        print("  filled: x \(place.minX) to \(place.maxX), y \(place.minY) to \(place.maxY)")
        print("  the system leaves \(place.minX - bounds.minX) and \(bounds.maxX - place.maxX)")
    }
    menu("Return to Previous Size")
}

_ = NSApplication.shared
look("at first")
let display = CGMainDisplayID()
let modes = CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] ?? []
for width in CommandLine.arguments.dropFirst().compactMap({ Int($0) }) {
    // Lasts as long as this program.
    guard let mode = modes.first(where: { $0.width == width }),
        CGDisplaySetDisplayMode(display, mode, nil) == .success
    else {
        print("no display of \(width)")
        continue
    }
    wait(4)
    look("of \(width)")
}
