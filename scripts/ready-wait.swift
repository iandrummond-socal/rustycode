// Usage: swift scripts/ready-wait.swift <process name> <t0 epoch seconds> <timeout s>
// Prints the milliseconds from t0 until the app's window shows the chat prompt box (an accessibility text area
// named "Prompt"), i.e. until the app is usable, not merely until a window exists. Polls every 50 ms.
import AppKit
import ApplicationServices
let args = CommandLine.arguments
guard args.count >= 4, let t0 = Double(args[2]), let limit = Double(args[3]) else { print("usage"); exit(2) }
func pid(_ name: String) -> pid_t? {
  NSWorkspace.shared.runningApplications.first { $0.localizedName == name }?.processIdentifier
}
func find(_ el: AXUIElement, _ depth: Int) -> Bool {
  if depth > 30 { return false }
  var role: CFTypeRef?
  AXUIElementCopyAttributeValue(el, kAXRoleAttribute as CFString, &role)
  if (role as? String) == kAXTextAreaRole as String {
    for attr in [kAXTitleAttribute, kAXDescriptionAttribute, kAXPlaceholderValueAttribute] {
      var v: CFTypeRef?
      AXUIElementCopyAttributeValue(el, attr as CFString, &v)
      if let s = v as? String, s.contains("Prompt") { return true }
    }
  }
  var kids: CFTypeRef?
  AXUIElementCopyAttributeValue(el, kAXChildrenAttribute as CFString, &kids)
  for k in (kids as? [AXUIElement]) ?? [] where find(k, depth + 1) { return true }
  return false
}
while Date().timeIntervalSince1970 - t0 < limit {
  if let p = pid(args[1]) {
    let app = AXUIElementCreateApplication(p)
    AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    AXUIElementSetAttributeValue(app, "AXEnhancedUserInterface" as CFString, kCFBooleanTrue)
    if find(app, 0) { print(Int((Date().timeIntervalSince1970 - t0) * 1000)); exit(0) }
  }
  usleep(50_000)
}
print("timeout"); exit(1)
