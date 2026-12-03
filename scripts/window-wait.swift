// Prints the milliseconds from `start` (epoch seconds, argv[2]) until the first on-screen window of the
// application named argv[1] is at least 400x300, or "timeout" after argv[3] seconds. No special permission needed.
import CoreGraphics
import Foundation

let owner = CommandLine.arguments[1]
let start = Double(CommandLine.arguments[2]) ?? Date().timeIntervalSince1970
let limit = Double(CommandLine.arguments[3]) ?? 90

while Date().timeIntervalSince1970 - start < limit {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    for w in list where (w[kCGWindowOwnerName as String] as? String) == owner {
        let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
        let width = (b["Width"] as? Double) ?? 0, height = (b["Height"] as? Double) ?? 0
        let alpha = (w[kCGWindowAlpha as String] as? Double) ?? 1
        if width >= 400 && height >= 300 && alpha > 0 {
            print(Int((Date().timeIntervalSince1970 - start) * 1000))
            exit(0)
        }
    }
    usleep(20_000)
}
print("timeout")
exit(1)
