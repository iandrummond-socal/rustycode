// Draws the RustyCode app icon (1024 px): a rust-orange pixel "r" on a dark rounded tile.
// Usage: swift scripts/make-icon.swift branding/icon-1024.png
import AppKit
let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "icon-1024.png"
let size = 1024
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8, samplesPerPixel: 4,
                           hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
// macOS icon grid: the tile fills 824 of 1024 px with a margin for the shadow.
let tile = NSRect(x: 100, y: 100, width: 824, height: 824)
NSColor(red: 0.105, green: 0.086, blue: 0.078, alpha: 1).setFill()
NSBezierPath(roundedRect: tile, xRadius: 185, yRadius: 185).fill()
let glyph = ["110", "101", "110", "101", "101"]
let cell: CGFloat = 112
let x0 = tile.midX - cell * 1.5, y0 = tile.midY + cell * 2.5
NSColor(red: 0.851, green: 0.337, blue: 0.122, alpha: 1).setFill()
for (r, row) in glyph.enumerated() {
  for (c, ch) in row.enumerated() where ch == "1" {
    NSRect(x: x0 + CGFloat(c) * cell, y: y0 - CGFloat(r + 1) * cell, width: cell, height: cell).fill()
  }
}
NSGraphicsContext.restoreGraphicsState()
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
