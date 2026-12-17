// Usage: swift window-info.swift [owner name, default RustyCode]
// Prints "<CGWindowID> <width>x<height> <x>,<y>" for the largest on-screen window the app owns, or exits 1 when
// none is on screen (hidden window, other Space, app not running). Read-only; needs no permission.
import CoreGraphics
import Foundation

let owner = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "RustyCode"
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
var best: (id: Int, w: Double, h: Double, x: Double, y: Double)?
for w in list where (w[kCGWindowOwnerName as String] as? String) == owner {
    let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let width = (b["Width"] as? Double) ?? 0, height = (b["Height"] as? Double) ?? 0
    let alpha = (w[kCGWindowAlpha as String] as? Double) ?? 1
    guard width >= 400, height >= 300, alpha > 0 else { continue }
    if best == nil || width * height > best!.w * best!.h {
        best = (w[kCGWindowNumber as String] as? Int ?? 0, width, height, (b["X"] as? Double) ?? 0, (b["Y"] as? Double) ?? 0)
    }
}
guard let b = best else { exit(1) }
print("\(b.id) \(Int(b.w))x\(Int(b.h)) \(Int(b.x)),\(Int(b.y))")
