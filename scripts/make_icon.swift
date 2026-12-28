// Builds DroidBridge's macOS .icns icon (or high-DPI PNG) from the master PNG
// (assets/branding/icon-source.png) or canonical SVG fallback.
//
// Usage:
//   swift scripts/make_icon.swift <source.png|source.svg> <out.icns>
//   swift scripts/make_icon.swift --png <source.png|source.svg> <out.png> [px]
import AppKit
import CoreGraphics

let args = CommandLine.arguments
let isPng = args.count >= 4 && args[1] == "--png"
guard (isPng && (args.count == 4 || args.count == 5)) || (!isPng && args.count == 3) else {
    FileHandle.standardError.write("usage: make_icon.swift [--png] <source> <out> [px]\n".data(using: .utf8)!)
    exit(1)
}
let src = URL(fileURLWithPath: isPng ? args[2] : args[1])
let out = URL(fileURLWithPath: isPng ? args[3] : args[2])

func srgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1.0) -> CGColor {
    CGColor(colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, components: [r, g, b, a])!
}

let sourceCGImage: CGImage? = {
    guard src.pathExtension.lowercased() == "png" else { return nil }
    guard let img = NSImage(contentsOf: src),
          let cgImg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
        FileHandle.standardError.write("error: failed to load PNG \(src.path)\n".data(using: .utf8)!)
        exit(1)
    }
    // Trim the outer black border framing the dark rounded tile in the 1254x1254 source PNG.
    if cgImg.width == 1254 && cgImg.height == 1254 {
        return cgImg.cropping(to: CGRect(x: 17, y: 8, width: 1220, height: 1220)) ?? cgImg
    }
    return cgImg
}()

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
    let tileMargin: CGFloat = fullBleed ? 4.0 * s : 24.0 * s
    let tileSide = CGFloat(px) - 2.0 * tileMargin
    let tileRadius: CGFloat = tileSide * 0.2237
    let tileRect = CGRect(x: tileMargin, y: tileMargin, width: tileSide, height: tileSide)
    let tilePath = CGPath(roundedRect: tileRect, cornerWidth: tileRadius, cornerHeight: tileRadius, transform: nil)

    if let cgImg = sourceCGImage {
        cg.saveGState()
        cg.addPath(tilePath)
        cg.clip()
        cg.interpolationQuality = .high
        cg.draw(cgImg, in: tileRect)
        cg.restoreGState()

        cg.saveGState()
        let borderInset = tileMargin + max(0.5, 0.75 * s)
        let borderRect = CGRect(
            x: borderInset,
            y: borderInset,
            width: CGFloat(px) - 2.0 * borderInset,
            height: CGFloat(px) - 2.0 * borderInset
        )
        let borderRadius = max(2.0, tileRadius - max(0.5, 0.75 * s))
        cg.addPath(CGPath(roundedRect: borderRect, cornerWidth: borderRadius, cornerHeight: borderRadius, transform: nil))
        cg.setStrokeColor(srgb(1, 1, 1, 0.10))
        cg.setLineWidth(max(1.0, 1.5 * s))
        cg.strokePath()
        cg.restoreGState()

        NSGraphicsContext.restoreGraphicsState()
        return rep.representation(using: .png, properties: [:])!
    }

    // Fallback geometric rendering when invoked with an SVG source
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

    let archGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            srgb(1.0, 0xC2 / 255, 0x88 / 255),
            srgb(1.0, 0x84 / 255, 0x32 / 255),
            srgb(0xEA / 255, 0x58 / 255, 0x0C / 255),
        ] as CFArray,
        locations: [0.0, 0.50, 1.0]
    )!
    let scale = tileSide / 232.0
    let originX = tileMargin - 12.0 * scale
    let originY = tileMargin - 12.0 * scale
    func pt(_ x: CGFloat, _ yTopDown: CGFloat) -> CGPoint {
        CGPoint(x: originX + x * scale, y: CGFloat(px) - (originY + yTopDown * scale))
    }
    cg.saveGState()
    let arch = CGMutablePath()
    arch.move(to: pt(64, 136))
    arch.addCurve(to: pt(192, 136), control1: pt(78, 66), control2: pt(178, 66))
    cg.addPath(arch.copy(strokingWithWidth: 19.0 * scale, lineCap: .round, lineJoin: .round, miterLimit: 4))
    cg.clip()
    cg.drawLinearGradient(archGrad, start: pt(64, 72), end: pt(192, 140), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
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
    ("icp4", 16),
    ("ic11", 32),
    ("ic12", 64),
    ("ic07", 128),
    ("ic13", 256),
    ("ic08", 256),
    ("ic14", 512),
    ("ic09", 512),
    ("ic10", 1024),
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
