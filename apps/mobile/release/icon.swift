// The app icon from the desktop's artwork: the same star and colours on a full
// square, because iOS and Android cut the corners themselves. 1024 px, opaque.
// Run from apps/mobile: swift release/icon.swift
import AppKit

let source = "../desktop/src/assets/brand/koompi-remote-icon.svg"
let rounded = try! NSRegularExpression(pattern: #"d="M228 0H796A[^"]*Z""#)
var svg = try! String(contentsOfFile: source, encoding: .utf8)
let range = NSRange(svg.startIndex..., in: svg)
precondition(rounded.numberOfMatches(in: svg, range: range) == 1, "the tile's outline changed: update this script")
svg = rounded.stringByReplacingMatches(in: svg, range: range, withTemplate: #"d="M0 0H1024V1024H0Z""#)

let side = 1024
let image = NSImage(data: Data(svg.utf8))!
let canvas = CGContext(
  data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0,
  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
NSGraphicsContext.current = NSGraphicsContext(cgContext: canvas, flipped: false)
image.draw(in: NSRect(x: 0, y: 0, width: side, height: side))
let png = NSBitmapImageRep(cgImage: canvas.makeImage()!).representation(using: .png, properties: [:])!
try! png.write(to: URL(fileURLWithPath: "assets/brand/icon.png"))
