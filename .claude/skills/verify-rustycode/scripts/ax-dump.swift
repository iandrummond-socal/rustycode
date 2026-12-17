// Usage: swift ax-dump.swift [process name, default RustyCode] [max depth, default 40]
// Prints the text the app's window exposes through macOS accessibility, one element per line, indented by depth:
//   <role> | <title or description or value>
// Read-only: it reads, never clicks or types. It sets AXManualAccessibility on the target, the same switch
// scripts/ready-wait.swift sets, because WKWebView exposes its page only after that.
// Needs the calling terminal app to be trusted under System Settings -> Privacy & Security -> Accessibility.
// Exit 2 = not trusted, 1 = app not running.
import AppKit
import ApplicationServices

let args = CommandLine.arguments
let name = args.count > 1 ? args[1] : "RustyCode"
let maxDepth = args.count > 2 ? Int(args[2]) ?? 40 : 40
guard AXIsProcessTrusted() else { FileHandle.standardError.write(Data("ax-dump: terminal is not trusted for Accessibility\n".utf8)); exit(2) }
guard let pid = NSWorkspace.shared.runningApplications.first(where: { $0.localizedName == name })?.processIdentifier else {
    FileHandle.standardError.write(Data("ax-dump: \(name) is not running\n".utf8)); exit(1)
}
let app = AXUIElementCreateApplication(pid)
AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue)

func str(_ el: AXUIElement, _ attr: String) -> String? {
    var v: CFTypeRef?
    AXUIElementCopyAttributeValue(el, attr as CFString, &v)
    return (v as? String).flatMap { $0.isEmpty ? nil : $0 }
}
func walk(_ el: AXUIElement, _ depth: Int) {
    if depth > maxDepth { return }
    let role = str(el, kAXRoleAttribute as String) ?? "?"
    let text = str(el, kAXTitleAttribute as String) ?? str(el, kAXDescriptionAttribute as String) ?? str(el, kAXValueAttribute as String)
    if let t = text { print(String(repeating: "  ", count: depth) + role + " | " + t.replacingOccurrences(of: "\n", with: " ")) }
    var kids: CFTypeRef?
    AXUIElementCopyAttributeValue(el, kAXChildrenAttribute as CFString, &kids)
    for k in (kids as? [AXUIElement]) ?? [] { walk(k, depth + 1) }
}
walk(app, 0)
