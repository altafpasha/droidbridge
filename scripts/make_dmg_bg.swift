// Generates the DroidBridge macOS DMG Finder background image (640x400 pt @ 2x Retina = 1280x800 px).
//
// Usage:
//   swift scripts/make_dmg_bg.swift <out.png>
import AppKit
import CoreGraphics

guard CommandLine.arguments.count == 2 else {
    FileHandle.standardError.write("usage: make_dmg_bg.swift <out.png>\n".data(using: .utf8)!)
    exit(1)
}
let outUrl = URL(fileURLWithPath: CommandLine.arguments[1])

let ptW: CGFloat = 640
let ptH: CGFloat = 400
let pxW = 1280
let pxH = 800

let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: pxW,
    pixelsHigh: pxH,
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
)!
rep.size = NSSize(width: ptW, height: ptH)

NSGraphicsContext.saveGraphicsState()
let gfx = NSGraphicsContext(bitmapImageRep: rep)!
NSGraphicsContext.current = gfx
let cg = gfx.cgContext

let cs = CGColorSpace(name: CGColorSpace.sRGB)!
func srgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1.0) -> CGColor {
    CGColor(colorSpace: cs, components: [r, g, b, a])!
}

// 1. Dark charcoal vertical backdrop gradient
let bgGrad = CGGradient(
    colorsSpace: cs,
    colors: [
        srgb(0x18 / 255, 0x18 / 255, 0x1D / 255),
        srgb(0x0D / 255, 0x0D / 255, 0x11 / 255),
    ] as CFArray,
    locations: [0.0, 1.0]
)!
cg.drawLinearGradient(
    bgGrad,
    start: CGPoint(x: ptW * 0.5, y: ptH),
    end: CGPoint(x: ptW * 0.5, y: 0),
    options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
)

// 2. Warm orange ambient glow behind the drag-and-drop arrow
let glowGrad = CGGradient(
    colorsSpace: cs,
    colors: [
        srgb(1.0, 0x8A / 255, 0x1E / 255, 0.20),
        srgb(0xEA / 255, 0x58 / 255, 0x0C / 255, 0.05),
        srgb(0x0D / 255, 0x0D / 255, 0x11 / 255, 0.0),
    ] as CFArray,
    locations: [0.0, 0.55, 1.0]
)!
cg.drawRadialGradient(
    glowGrad,
    startCenter: CGPoint(x: ptW * 0.5, y: ptH * 0.52),
    startRadius: 0,
    endCenter: CGPoint(x: ptW * 0.5, y: ptH * 0.52),
    endRadius: 210,
    options: []
)

// 3. Subtle card frames behind drop targets (centered at y_top=195 -> y_cg=205)
let cardY: CGFloat = ptH - 195.0 - 74.0
for cx in [CGFloat(175.0), CGFloat(465.0)] {
    let rect = CGRect(x: cx - 74.0, y: cardY, width: 148.0, height: 148.0)
    let path = CGPath(roundedRect: rect, cornerWidth: 24, cornerHeight: 24, transform: nil)
    cg.saveGState()
    cg.addPath(path)
    cg.setFillColor(srgb(1, 1, 1, 0.035))
    cg.fillPath()
    cg.addPath(path)
    cg.setStrokeColor(srgb(1, 1, 1, 0.08))
    cg.setLineWidth(1.0)
    cg.strokePath()
    cg.restoreGState()
}

// 4. Warm amber transfer arrow between DroidBridge.app and Applications
let arrowY: CGFloat = ptH - 195.0
cg.saveGState()
cg.setStrokeColor(srgb(1.0, 0x8A / 255, 0x24 / 255, 0.85))
cg.setLineWidth(3.0)
cg.setLineCap(.round)
cg.setLineJoin(.round)
cg.move(to: CGPoint(x: 274, y: arrowY))
cg.addLine(to: CGPoint(x: 364, y: arrowY))
cg.move(to: CGPoint(x: 353, y: arrowY + 9))
cg.addLine(to: CGPoint(x: 365, y: arrowY))
cg.addLine(to: CGPoint(x: 353, y: arrowY - 9))
cg.strokePath()
cg.restoreGState()

// 5. Header & helper typography (Cocoa top-down coordinates via NSString)
func drawCentered(_ text: String, yFromTop: CGFloat, font: NSFont, color: NSColor) {
    let attrs: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: color,
    ]
    let str = NSAttributedString(string: text, attributes: attrs)
    let sz = str.size()
    let drawPoint = NSPoint(x: (ptW - sz.width) * 0.5, y: ptH - yFromTop - sz.height)
    str.draw(at: drawPoint)
}

drawCentered(
    "DroidBridge",
    yFromTop: 28,
    font: NSFont.systemFont(ofSize: 23, weight: .bold),
    color: NSColor(srgbRed: 0.96, green: 0.96, blue: 0.97, alpha: 1.0)
)
drawCentered(
    "Drag DroidBridge into Applications to install",
    yFromTop: 60,
    font: NSFont.systemFont(ofSize: 13, weight: .medium),
    color: NSColor(srgbRed: 0.65, green: 0.65, blue: 0.70, alpha: 1.0)
)
drawCentered(
    "Unsigned local release: Right-click DroidBridge in Applications → Open on first launch.",
    yFromTop: 362,
    font: NSFont.systemFont(ofSize: 11, weight: .regular),
    color: NSColor(srgbRed: 0.52, green: 0.52, blue: 0.57, alpha: 1.0)
)

NSGraphicsContext.restoreGraphicsState()

try FileManager.default.createDirectory(at: outUrl.deletingLastPathComponent(), withIntermediateDirectories: true)
guard let png = rep.representation(using: .png, properties: [:]) else {
    FileHandle.standardError.write("error: failed to encode DMG background PNG\n".data(using: .utf8)!)
    exit(1)
}
try png.write(to: outUrl, options: .atomic)
