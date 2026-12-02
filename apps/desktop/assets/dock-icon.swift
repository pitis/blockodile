// Makes the Dock icon the way macOS draws app icons: a 1024 canvas, an 824 dark tile 100 in with a soft shadow
// and a light top rim, the crocodile centred on it at about seven tenths of the tile (like Brave's lion).
//   swift apps/desktop/assets/dock-icon.swift docs/branding/blockodile/blockodile-head.svg /tmp/dock.png
//   sips -z 512 512 /tmp/dock.png --out apps/desktop/assets/blockodile-512.png
import AppKit
let args = CommandLine.arguments
guard let src = NSImage(contentsOfFile: args[1]), let cg = src.cgImage(forProposedRect: nil, context: nil, hints: nil) else { fatalError("read") }
let size = 1024, tile = CGRect(x: 100, y: 100, width: 824, height: 824)
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
let path = CGPath(roundedRect: tile, cornerWidth: 185, cornerHeight: 185, transform: nil)
func gray(_ w: CGFloat, _ a: CGFloat = 1) -> CGColor { NSColor(srgbRed: w, green: w, blue: w, alpha: a).cgColor }
func vertical(_ top: CGColor, _ bottom: CGColor) {
  let g = CGGradient(colorsSpace: nil, colors: [top, bottom] as CFArray, locations: [0, 1])!
  ctx.drawLinearGradient(g, start: CGPoint(x: 0, y: tile.maxY), end: CGPoint(x: 0, y: tile.minY), options: [])
}
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -10), blur: 20, color: gray(0, 0.3))
ctx.addPath(path); ctx.setFillColor(gray(0.1)); ctx.fillPath()
ctx.restoreGState()
ctx.saveGState(); ctx.addPath(path); ctx.clip(); vertical(gray(0.17), gray(0.07)); ctx.restoreGState()
// The rim: a 3 px edge at 1024, brighter at the top, as the light falls on macOS's own icons.
ctx.saveGState(); ctx.addPath(path.copy(strokingWithWidth: 6, lineCap: .butt, lineJoin: .round, miterLimit: 1)); ctx.clip()
ctx.addPath(path); ctx.clip(); vertical(gray(1, 0.22), gray(1, 0.04)); ctx.restoreGState()
let logo: CGFloat = 700
ctx.draw(cg, in: CGRect(x: (1024 - logo) / 2, y: (1024 - logo) / 2, width: logo, height: logo))
let out = NSBitmapImageRep(cgImage: ctx.makeImage()!)
try! out.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))
