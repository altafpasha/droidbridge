// Builds DroidBridge's macOS .icns icon (or high-DPI PNG) using crisp CoreGraphics gradients
// matching the canonical vector geometry in assets/branding/icon.svg.
//
// Usage:
//   swift scripts/make_icon.swift <source.svg> <out.icns>
//   swift scripts/make_icon.swift --png <source.svg> <out.png> [px]
import AppKit
import CoreGraphics

let args = CommandLine.arguments
let isPng = args.count >= 4 && args[1] == "--png"
guard (isPng && (args.count == 4 || args.count == 5)) || (!isPng && args.count == 3) else {
    FileHandle.standardError.write("usage: make_icon.swift [--png] <source.svg> <out> [px]\n".data(using: .utf8)!)
    exit(1)
}
let out = URL(fileURLWithPath: isPng ? args[3] : args[2])

func srgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1.0) -> CGColor {
    CGColor(colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, components: [r, g, b, a])!
}

func render(_ px: Int, fullBleed: Bool = false) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: px,
        pixelsHigh: px,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    NSGraphicsContext.saveGraphicsState()
    let gfx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = gfx
    let cg = gfx.cgContext
    let cs = CGColorSpace(name: CGColorSpace.sRGB)!

    let s = CGFloat(px) / 256.0
    let tileMargin: CGFloat = fullBleed ? 12.0 * s : 24.0 * s
    let tileSide = CGFloat(px) - 2.0 * tileMargin
    let tileRadius: CGFloat = tileSide * (52.0 / 232.0)
    let tileRect = CGRect(x: tileMargin, y: tileMargin, width: tileSide, height: tileSide)

    // 1. Rounded-square dark charcoal background
    let tilePath = CGPath(roundedRect: tileRect, cornerWidth: tileRadius, cornerHeight: tileRadius, transform: nil)
    cg.saveGState()
    cg.addPath(tilePath)
    cg.clip()

    let bgGrad = CGGradient(
        colorsSpace: cs,
        colors: [srgb(0x28 / 255, 0x28 / 255, 0x2C / 255), srgb(0x0B / 255, 0x0B / 255, 0x0D / 255)] as CFArray,
        locations: [0.0, 1.0]
    )!
    cg.drawLinearGradient(
        bgGrad,
        start: CGPoint(x: tileRect.midX, y: tileRect.maxY),
        end: CGPoint(x: tileRect.midX, y: tileRect.minY),
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    )

    // 2. Warm radial ambient glow behind the bridge
    let center = CGPoint(x: CGFloat(px) * 0.5, y: CGFloat(px) * 0.5)
    let glowGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            srgb(1.0, 0x8C / 255, 0x3B / 255, 0.34),
            srgb(0xEA / 255, 0x58 / 255, 0x0C / 255, 0.11),
            srgb(0x0B / 255, 0x0B / 255, 0x0D / 255, 0.0),
        ] as CFArray,
        locations: [0.0, 0.52, 1.0]
    )!
    cg.drawRadialGradient(
        glowGrad,
        startCenter: center,
        startRadius: 0,
        endCenter: center,
        endRadius: tileSide * 0.44,
        options: []
    )
    cg.restoreGState()

    // Specular 1 px hairline border
    cg.saveGState()
    let borderInset = tileMargin + max(1.0, s)
    let borderRect = CGRect(x: borderInset, y: borderInset, width: CGFloat(px) - 2.0 * borderInset, height: CGFloat(px) - 2.0 * borderInset)
    let borderRadius = max(2.0, tileRadius - max(1.0, s))
    cg.addPath(CGPath(roundedRect: borderRect, cornerWidth: borderRadius, cornerHeight: borderRadius, transform: nil))
    cg.setStrokeColor(srgb(1, 1, 1, 0.11))
    cg.setLineWidth(max(1.0, 1.6 * s))
    cg.strokePath()
    cg.restoreGState()

    let scale = tileSide / 232.0
    let originX = tileMargin - 12.0 * scale
    let originY = tileMargin - 12.0 * scale
    func pt(_ x: CGFloat, _ yTopDown: CGFloat) -> CGPoint {
        CGPoint(x: originX + x * scale, y: CGFloat(px) - (originY + yTopDown * scale))
    }

    let archGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            srgb(1.0, 0xC2 / 255, 0x88 / 255),
            srgb(1.0, 0x84 / 255, 0x32 / 255),
            srgb(0xEA / 255, 0x58 / 255, 0x0C / 255),
        ] as CFArray,
        locations: [0.0, 0.50, 1.0]
    )!
    let deckGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            srgb(1.0, 0x9A / 255, 0x4D / 255),
            srgb(0xC2 / 255, 0x41 / 255, 0x0C / 255),
        ] as CFArray,
        locations: [0.0, 1.0]
    )!

    // 3. Sweeping overhead bridge arch
    cg.saveGState()
    let arch = CGMutablePath()
    arch.move(to: pt(64, 136))
    arch.addCurve(to: pt(192, 136), control1: pt(78, 66), control2: pt(178, 66))
    let strokedArch = arch.copy(
        strokingWithWidth: 19.0 * scale,
        lineCap: .round,
        lineJoin: .round,
        miterLimit: 4
    )
    cg.addPath(strokedArch)
    cg.clip()
    cg.drawLinearGradient(
        archGrad,
        start: pt(64, 72),
        end: pt(192, 140),
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    )
    cg.restoreGState()

    // 4. Left & right grounded support piers beneath deck
    for leftX in [CGFloat(64.0), CGFloat(170.0)] {
        cg.saveGState()
        let bl = pt(leftX, 188)
        let tr = pt(leftX + 22, 146)
        let rect = CGRect(x: bl.x, y: bl.y, width: tr.x - bl.x, height: tr.y - bl.y)
        cg.addPath(CGPath(roundedRect: rect, cornerWidth: 11.0 * scale, cornerHeight: 11.0 * scale, transform: nil))
        cg.clip()
        cg.drawLinearGradient(
            deckGrad,
            start: pt(leftX, 146),
            end: pt(leftX, 188),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
        cg.restoreGState()
    }

    // 5. Continuous horizontal transfer bridge deck
    cg.saveGState()
    let deckBL = pt(48, 156)
    let deckTR = pt(208, 136)
    let deckRect = CGRect(x: deckBL.x, y: deckBL.y, width: deckTR.x - deckBL.x, height: deckTR.y - deckBL.y)
    cg.addPath(CGPath(roundedRect: deckRect, cornerWidth: 10.0 * scale, cornerHeight: 10.0 * scale, transform: nil))
    cg.clip()
    cg.drawLinearGradient(
        archGrad,
        start: pt(48, 136),
        end: pt(208, 156),
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    )
    cg.restoreGState()

    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

try FileManager.default.createDirectory(at: out.deletingLastPathComponent(), withIntermediateDirectories: true)

if isPng {
    let sizePx = args.count == 5 ? (Int(args[4]) ?? 256) : 256
    try render(sizePx, fullBleed: true).write(to: out, options: .atomic)
    exit(0)
}

func appendUInt32BE(_ v: UInt32, to data: inout Data) {
    var be = v.bigEndian
    withUnsafeBytes(of: &be) { data.append(contentsOf: $0) }
}

let chunks: [(String, Int)] = [
    ("ic07", 128),
    ("ic13", 256),
    ("ic08", 256),
    ("ic14", 512),
    ("ic09", 512),
    ("ic10", 1024),
    ("ic11", 32),
    ("ic12", 64),
]

var body = Data()
for (tag, px) in chunks {
    let png = render(px, fullBleed: false)
    body.append(contentsOf: tag.utf8)
    appendUInt32BE(UInt32(8 + png.count), to: &body)
    body.append(png)
}

var icns = Data("icns".utf8)
appendUInt32BE(UInt32(8 + body.count), to: &icns)
icns.append(body)
try icns.write(to: out, options: .atomic)
