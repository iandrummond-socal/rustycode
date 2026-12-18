// Draws "Buddy", the desktop buddy's robot: a 512 x 640 atlas of 4 frames by 5 clips (DESIGN CONTRACTS, "Clips").
// Each 128 px cell is a 32 x 32 pixel grid scaled by 4, so edges stay crisp at any size.
// Usage: swift scripts/make-buddy.swift src-tauri/assets/buddy/buddy.png [--sheet review.png]
// The optional review sheet shows every clip enlarged on dark and light backgrounds; it is not committed.
import AppKit

let args = CommandLine.arguments
let out = args.count > 1 && !args[1].hasPrefix("--") ? args[1] : "buddy.png"
let sheetPath: String? = args.firstIndex(of: "--sheet").flatMap { $0 + 1 < args.count ? args[$0 + 1] : nil }

// MARK: palette (index 0 is transparent)

let palette: [(UInt8, UInt8, UInt8)] = [
  (0, 0, 0),
  (0x1B, 0x16, 0x14),  // 1 outline and face: the icon's near-black
  (0xD9, 0x56, 0x1F),  // 2 body: the icon's rust
  (0xF2, 0x84, 0x48),  // 3 highlight
  (0xA3, 0x3D, 0x15),  // 4 shadow
  (0xFF, 0xE8, 0xB8),  // 5 eyes
  (0xFF, 0xC2, 0x4A),  // 6 warm glow
  (0x3B, 0x82, 0xF6),  // 7 working blue (D25)
  (0xA9, 0xCC, 0xFF),  // 8 working eyes
  (0xFF, 0x5A, 0x1F),  // 9 waiting orange (D25)
  (0xC8, 0x1E, 0x3A),  // 10 failed red (D25)
  (0x6E, 0x62, 0x5C),  // 11 dim eyes
  (0x8C, 0x86, 0x82),  // 12 smoke
  (0x4A, 0x40, 0x3B),  // 13 keys
  (0x5E, 0x1E, 0x14),  // 14 failed bulb, dim
  (0xC9, 0xC1, 0xBB),  // 15 keyboard frame
]
let T: UInt8 = 0, K: UInt8 = 1, B: UInt8 = 2, HI: UInt8 = 3, SH: UInt8 = 4, EYE: UInt8 = 5, GLOW: UInt8 = 6
let BLUE: UInt8 = 7, BLUEEYE: UInt8 = 8, WAIT: UInt8 = 9, RED: UInt8 = 10, DIM: UInt8 = 11, SMOKE: UInt8 = 12
let KEYS: UInt8 = 13, DEADBULB: UInt8 = 14, KEYFRAME: UInt8 = 15

// MARK: one frame on the 32 x 32 grid (y grows downwards)

struct Grid {
  var px = [[UInt8]](repeating: [UInt8](repeating: 0, count: 32), count: 32)
  mutating func set(_ x: Int, _ y: Int, _ c: UInt8) {
    if x >= 0 && x < 32 && y >= 0 && y < 32 { px[y][x] = c }
  }
  mutating func fill(_ x0: Int, _ y0: Int, _ x1: Int, _ y1: Int, _ c: UInt8) {
    for y in y0...y1 { for x in x0...x1 { set(x, y, c) } }
  }
  /// Draws on both sides of the centre line (between columns 15 and 16).
  mutating func mirror(_ x0: Int, _ y0: Int, _ x1: Int, _ y1: Int, _ c: UInt8) {
    fill(x0, y0, x1, y1, c)
    fill(31 - x1, y0, 31 - x0, y1, c)
  }
  /// A one-pixel dark outline around every drawn pixel, so the robot reads on light wallpaper too.
  mutating func outline() {
    let src = px
    for y in 0..<32 {
      for x in 0..<32 where src[y][x] == T {
        let near = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].contains { (nx, ny) in
          nx >= 0 && nx < 32 && ny >= 0 && ny < 32 && src[ny][nx] != T
        }
        if near { px[y][x] = K }
      }
    }
  }
}

enum Eyes { case open, blink, half, happy, down, wide, dim, sad }
enum Arm { case down, raised, waving, typing, typingUp, cheer }
enum Antenna { case up, bent, droop }

struct Pose {
  var ground = 0         // whole robot shift; negative is up (a hop)
  var squash = false     // crouch: legs shorten by one row, everything above sinks
  var headDrop = 0       // head sinks into the body (breathing, drooping)
  var eyes = Eyes.open
  var left = Arm.down
  var right = Arm.down
  var antenna = Antenna.up
  var bulb = GLOW
  var core = GLOW
  var keyboard = false
  var activeKey = -1     // which key glows under a typing hand
  var smoke = 0
}

func draw(_ p: Pose) -> Grid {
  var g = Grid()
  let sq = p.squash ? 1 : 0
  let bt = 18 + p.ground + sq          // body top
  let ht = 8 + p.ground + sq + p.headDrop  // head top

  // Legs and feet. The feet's bottom row is 27, so with the outline the robot stands on row 28 = pixel 116.
  let feetTop = 26 + p.ground
  for legRow in (bt + 6)..<feetTop { g.mirror(12, legRow, 13, legRow, SH) }
  g.mirror(11, feetTop, 14, feetTop + 1, B)
  g.mirror(11, feetTop, 14, feetTop, HI)

  // Body with a glowing core.
  g.fill(10, bt, 21, bt + 5, B)
  g.fill(10, bt, 21, bt, HI)
  g.fill(10, bt + 5, 21, bt + 5, SH)
  g.fill(21, bt + 1, 21, bt + 5, SH)
  g.fill(15, bt + 2, 16, bt + 3, p.core)

  // Arms, drawn before the head so a drooping head sits over them.
  func arm(_ a: Arm, right: Bool) {
    func f(_ x0: Int, _ y0: Int, _ x1: Int, _ y1: Int, _ c: UInt8) {
      if right { g.fill(31 - x1, y0, 31 - x0, y1, c) } else { g.fill(x0, y0, x1, y1, c) }
    }
    switch a {
    case .down:
      f(8, bt + 1, 9, bt + 4, B); f(8, bt + 1, 8, bt + 4, HI); f(8, bt + 5, 9, bt + 5, SH)
    case .raised, .waving:
      // Shoulder, elbow out, forearm up past the top of the head, a mitten hand on top.
      // The wave drops the hand two rows, so the two frames swing.
      let top = a == .raised ? bt - 14 : bt - 12
      f(8, bt + 1, 9, bt + 2, B)
      f(6, bt, 7, bt + 1, B)
      f(4, bt - 1, 5, bt, B)
      f(2, top + 3, 3, bt - 1, B); f(2, top + 3, 2, bt - 1, HI)
      f(2, top, 4, top + 2, HI)
    case .cheer:
      // Both-arms-up shape, straighter and higher than a wave.
      f(8, bt, 9, bt + 1, B)
      f(6, bt - 2, 7, bt, B)
      f(4, bt - 2, 5, bt - 1, B)
      f(2, bt - 9, 3, bt - 2, B); f(2, bt - 9, 2, bt - 2, HI)
      f(2, bt - 12, 4, bt - 10, HI)
    case .typing, .typingUp:
      // Elbow out, a mitten hand on the keyboard; a lifted hand sits one row higher.
      let lift = a == .typingUp ? 1 : 0
      f(8, bt + 1, 9, bt + 1, B)
      f(6, bt + 2 - lift, 8, bt + 3 - lift, HI)
    }
  }
  arm(p.left, right: false)
  arm(p.right, right: true)

  // Head: a rounded box with side bolts and a dark screen face.
  g.fill(7, ht, 24, ht + 9, B)
  g.fill(8, ht, 23, ht, HI)
  g.fill(7, ht + 1, 7, ht + 8, HI)
  g.fill(8, ht + 9, 23, ht + 9, SH)
  g.fill(24, ht + 1, 24, ht + 8, SH)
  for (x, y) in [(7, ht), (24, ht), (7, ht + 9), (24, ht + 9)] { g.set(x, y, T) }
  g.mirror(5, ht + 4, 6, ht + 6, SH)
  g.mirror(5, ht + 4, 5, ht + 4, HI)
  g.fill(9, ht + 2, 22, ht + 7, K)

  // Eyes on the face screen.
  let ey = ht + 3
  switch p.eyes {
  case .open: g.mirror(11, ey, 12, ey + 2, EYE)
  case .wide: g.mirror(10, ey, 12, ey + 2, EYE); g.mirror(10, ey, 10, ey, HI)
  case .blink: g.mirror(10, ey + 2, 13, ey + 2, EYE)
  case .half: g.mirror(11, ey + 1, 12, ey + 2, EYE)
  case .down: g.mirror(11, ey + 1, 12, ey + 3, BLUEEYE)
  case .happy:
    g.mirror(11, ey, 12, ey, EYE); g.mirror(10, ey + 1, 10, ey + 2, EYE); g.mirror(13, ey + 1, 13, ey + 2, EYE)
  case .dim: g.mirror(11, ey + 2, 12, ey + 3, DIM)
  case .sad:
    // Heavy lids slanting down to the outside, dim and low.
    g.mirror(10, ey + 2, 12, ey + 2, DIM); g.mirror(10, ey + 3, 10, ey + 3, DIM)
  }

  // Antenna with a status bulb.
  switch p.antenna {
  case .up:
    g.fill(15, ht - 1, 16, ht - 1, SH)
    g.fill(15, ht - 3, 16, ht - 2, p.bulb)
  case .bent:
    g.fill(15, ht - 1, 16, ht - 1, SH)
    g.fill(17, ht - 2, 17, ht - 2, SH)
    g.fill(18, ht - 3, 19, ht - 2, p.bulb)
  case .droop:
    g.fill(15, ht - 1, 16, ht - 1, SH)
    g.fill(17, ht - 2, 18, ht - 2, SH)
    g.fill(19, ht - 2, 20, ht - 1, p.bulb)
  }

  // A desk keyboard in front of the body, with one glowing key under the active hand.
  if p.keyboard {
    // Wider than the body, so the working silhouette differs from idle even at 48 px.
    let ky = bt + 4
    g.fill(4, ky, 27, ky, KEYFRAME)
    g.fill(4, ky + 1, 27, ky + 1, K)
    for i in 0..<11 {
      let x = 5 + i * 2
      g.fill(x, ky + 1, x, ky + 1, i == p.activeKey ? BLUE : KEYS)
    }
  }

  // Failure smoke curling up from the antenna.
  if p.smoke > 0 {
    let sx = 22, sy = ht - 3
    g.fill(sx, sy, sx + 1, sy, SMOKE)
    if p.smoke > 1 { g.fill(sx + 2, sy - 2, sx + 3, sy - 1, SMOKE) }
    if p.smoke > 2 { g.fill(sx + 1, sy - 5, sx + 2, sy - 4, SMOKE) }
  }

  g.outline()
  return g
}

// MARK: the five clips, four frames each (row order is the clip table's)

let clips: [[Pose]] = [
  // idle: open, blink, opening, then a slow breath where the head settles one row.
  [Pose(), Pose(eyes: .blink), Pose(eyes: .half), Pose(headDrop: 1)],
  // work: eyes on the keys, hands alternating, the bulb flickering blue.
  [Pose(eyes: .down, left: .typingUp, right: .typing, bulb: BLUE, core: BLUE, keyboard: true, activeKey: 8),
   Pose(eyes: .down, left: .typing, right: .typingUp, bulb: BLUEEYE, core: BLUE, keyboard: true, activeKey: 1),
   Pose(eyes: .down, left: .typingUp, right: .typing, bulb: BLUE, core: BLUE, keyboard: true, activeKey: 7),
   Pose(eyes: .down, left: .typing, right: .typingUp, bulb: BLUEEYE, core: BLUE, keyboard: true, activeKey: 2)],
  // wait: wide eyes, one hand up and waving, the bulb pulsing in the waiting colour.
  [Pose(eyes: .wide, right: .raised, bulb: WAIT, core: WAIT),
   Pose(eyes: .wide, right: .waving, bulb: EYE, core: WAIT),
   Pose(eyes: .wide, right: .raised, bulb: WAIT, core: WAIT),
   Pose(eyes: .wide, right: .waving, bulb: EYE, core: WAIT)],
  // error: the head sinks, the antenna wilts, the eyes dim and a puff of smoke rises; holds the last.
  [Pose(headDrop: 1, eyes: .half, bulb: RED, core: RED),
   Pose(headDrop: 2, eyes: .dim, antenna: .bent, bulb: RED, core: DEADBULB, smoke: 1),
   Pose(headDrop: 3, eyes: .sad, antenna: .droop, bulb: DEADBULB, core: DEADBULB, smoke: 2),
   Pose(headDrop: 3, eyes: .sad, antenna: .droop, bulb: DEADBULB, core: DEADBULB, smoke: 3)],
  // celebrate: crouch, hop with arms up, land cheering, settle; holds the last.
  [Pose(squash: true, eyes: .happy),
   Pose(ground: -3, eyes: .happy, left: .cheer, right: .cheer, bulb: EYE),
   Pose(eyes: .happy, left: .cheer, right: .cheer, bulb: EYE),
   Pose(eyes: .happy)],
]

// MARK: render the atlas

let scale = 4, cell = 128, cols = 4
let width = cell * cols, height = cell * clips.count
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
                           samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                           bytesPerRow: width * 4, bitsPerPixel: 32)!
let data = rep.bitmapData!
for i in 0..<(width * height * 4) { data[i] = 0 }
for (row, frames) in clips.enumerated() {
  for (col, pose) in frames.enumerated() {
    let g = draw(pose)
    for gy in 0..<32 {
      for gx in 0..<32 where g.px[gy][gx] != T {
        let (r, gg, b) = palette[Int(g.px[gy][gx])]
        for dy in 0..<scale {
          for dx in 0..<scale {
            let x = col * cell + gx * scale + dx, y = row * cell + gy * scale + dy
            let o = (y * width + x) * 4
            data[o] = r; data[o + 1] = gg; data[o + 2] = b; data[o + 3] = 255
          }
        }
      }
    }
  }
}
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))

// MARK: optional review sheet

if let sheetPath = sheetPath {
  let atlas = rep.cgImage!
  let names = ["idle", "working", "needs you", "failed", "finished"]
  let big = 256, label = 190, gap = 40, pad = 30
  let small = 48, smallRowH = 120
  let panelW = big * cols
  let W = pad + label + panelW + gap + panelW + pad
  let H = pad + 50 + big * clips.count + gap + smallRowH * 2 + pad
  let sheet = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: W, pixelsHigh: H, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                               bytesPerRow: 0, bitsPerPixel: 0)!
  NSGraphicsContext.saveGraphicsState()
  let ctx = NSGraphicsContext(bitmapImageRep: sheet)!
  NSGraphicsContext.current = ctx
  let cg = ctx.cgContext
  // Flip so y grows downwards like the grid.
  cg.translateBy(x: 0, y: CGFloat(H)); cg.scaleBy(x: 1, y: -1)
  NSColor(white: 0.55, alpha: 1).setFill(); NSRect(x: 0, y: 0, width: W, height: H).fill()
  let dark = NSColor(red: 0.12, green: 0.13, blue: 0.16, alpha: 1)
  let light = NSColor(red: 0.93, green: 0.93, blue: 0.91, alpha: 1)
  func text(_ s: String, _ x: Int, _ y: Int, _ size: CGFloat, _ color: NSColor) {
    NSGraphicsContext.saveGraphicsState()
    cg.translateBy(x: CGFloat(x), y: CGFloat(y) + size); cg.scaleBy(x: 1, y: -1)
    (s as NSString).draw(at: .zero, withAttributes: [.font: NSFont.boldSystemFont(ofSize: size), .foregroundColor: color])
    NSGraphicsContext.restoreGraphicsState()
  }
  func sprite(_ row: Int, _ col: Int, _ x: Int, _ y: Int, _ size: Int, crisp: Bool) {
    let crop = atlas.cropping(to: CGRect(x: col * cell, y: row * cell, width: cell, height: cell))!
    cg.interpolationQuality = crisp ? .none : .high
    NSGraphicsContext.saveGraphicsState()
    cg.translateBy(x: CGFloat(x), y: CGFloat(y + size)); cg.scaleBy(x: 1, y: -1)
    cg.draw(crop, in: CGRect(x: 0, y: 0, width: size, height: size))
    NSGraphicsContext.restoreGraphicsState()
  }
  let x1 = pad + label, x2 = x1 + panelW + gap, top = pad + 50
  text("Buddy - frames at 2x, on dark and light", pad, pad, 28, .black)
  dark.setFill(); NSRect(x: x1, y: top, width: panelW, height: big * clips.count).fill()
  light.setFill(); NSRect(x: x2, y: top, width: panelW, height: big * clips.count).fill()
  for r in 0..<clips.count {
    text(names[r], pad, top + r * big + big / 2 - 16, 30, .black)
    for c in 0..<cols {
      sprite(r, c, x1 + c * big, top + r * big, big, crisp: true)
      sprite(r, c, x2 + c * big, top + r * big, big, crisp: true)
    }
  }
  // 48 px sample: each clip's still frame, as it would look when small.
  let stills = [0, 0, 1, 3, 2]
  let sy = top + big * clips.count + gap
  for (i, bg) in [dark, light].enumerated() {
    let y = sy + i * smallRowH
    text(i == 0 ? "48 px, dark" : "48 px, light", pad, y + smallRowH / 2 - 14, 24, .black)
    bg.setFill(); NSRect(x: x1, y: y, width: panelW * 2 + gap, height: smallRowH - 10).fill()
    for (r, still) in stills.enumerated() {
      let x = x1 + 20 + r * 200
      sprite(r, still, x, y + 20, small, crisp: false)
      text(names[r], x + 56, y + 36, 18, i == 0 ? .white : .black)
    }
  }
  NSGraphicsContext.restoreGraphicsState()
  try! sheet.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: sheetPath))
}
