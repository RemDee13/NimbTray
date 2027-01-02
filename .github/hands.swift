// Presses and looks like a person, for a trial of the program on a Mac.
import AppKit

func post(_ event: CGEvent?) {
    event?.post(tap: .cghidEventTap)
    usleep(60_000)
}

let words = Array(CommandLine.arguments.dropFirst())
let source = CGEventSource(stateID: .hidSystemState)
switch words.first {
case "key":
    // A key by its number on the keyboard, and what is held with it.
    var flags: CGEventFlags = []
    if words.contains("ctrl") { flags.insert(.maskControl) }
    if words.contains("alt") { flags.insert(.maskAlternate) }
    if words.contains("cmd") { flags.insert(.maskCommand) }
    // A real keyboard marks its arrows so, and the system looks for it in a shortcut.
    if (123...126).contains(Int(words[1])!) { flags.formUnion([.maskSecondaryFn, .maskNumericPad]) }
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(words[1])!, keyDown: down)
        event?.flags = flags
        post(event)
    }
case "type":
    for letter in words[1].utf16 {
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
            event?.keyboardSetUnicodeString(stringLength: 1, unicodeString: [letter])
            post(event)
        }
    }
case "press":
    let place = CGPoint(x: Double(words[1])!, y: Double(words[2])!)
    for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        post(CGEvent(mouseEventSource: source, mouseType: kind, mouseCursorPosition: place, mouseButton: .left))
    }
case "room":
    // What the menu bar and the Dock leave free, from the upper edge.
    _ = NSApplication.shared
    let screen = NSScreen.main!
    let free = screen.visibleFrame
    print(Int(free.minX), Int(screen.frame.maxY - free.maxY), Int(free.width), Int(free.height))
case "windows":
    // Every window of a program: layer, place and size.
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    for window in all where window[kCGWindowOwnerName as String] as? String == words[1] {
        let place = CGRect(dictionaryRepresentation: window[kCGWindowBounds as String] as! CFDictionary)!
        let layer = window[kCGWindowLayer as String] as? Int ?? 0
        print(layer, Int(place.minX), Int(place.minY), Int(place.width), Int(place.height))
    }
default:
    print("key, type, press, room or windows")
    exit(2)
}
