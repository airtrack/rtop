#!/usr/bin/env bash
set -euo pipefail

# Packages `rtop` into a standalone macOS application bundle at `dist/rtop.app`.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
APP_NAME="rtop"
BUNDLE_ID="com.rtop.monitor"
VERSION="$(awk -F '"' '/^version =/ { print $2; exit }' "${ROOT_DIR}/Cargo.toml")"

DIST_DIR="${ROOT_DIR}/dist"
APP_BUNDLE="${DIST_DIR}/${APP_NAME}.app"
CONTENTS_DIR="${APP_BUNDLE}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"

echo "==> Building ${APP_NAME} v${VERSION} (release)..."
cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml"

rm -rf "${APP_BUNDLE}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}"

cp "${ROOT_DIR}/target/release/${APP_NAME}" "${MACOS_DIR}/${APP_NAME}"
chmod +x "${MACOS_DIR}/${APP_NAME}"

# Render crisp vector PNGs at every macOS icon resolution via CoreGraphics and write standard `.icns`.
TMP_DIR="$(mktemp -d /tmp/rtop-bundle.XXXXXX)"
trap 'rm -rf "${TMP_DIR}"' EXIT

echo "==> Generating macOS .icns app icon..."
swift -module-cache-path "${TMP_DIR}/swift-cache" - "${RESOURCES_DIR}/${APP_NAME}.icns" <<'SWIFT'
import AppKit
import CoreGraphics
import Foundation

let outPath = CommandLine.arguments[1]
let colorSpace = CGColorSpaceCreateDeviceRGB()

func renderIconPng(pixels: Int) -> Data {
    guard let ctx = CGContext(
        data: nil,
        width: pixels,
        height: pixels,
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: colorSpace,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else {
        fatalError("Failed to create CGContext")
    }

    let scale = CGFloat(pixels) / 1024.0
    ctx.translateBy(x: 0, y: CGFloat(pixels))
    ctx.scaleBy(x: scale, y: -scale)

    let rect = CGRect(x: 64, y: 64, width: 896, height: 896)
    let squircle = CGPath(roundedRect: rect, cornerWidth: 205, cornerHeight: 205, transform: nil)
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.clip()

    let bgColors = [
        CGColor(red: 1.000, green: 1.000, blue: 1.000, alpha: 1.0),
        CGColor(red: 0.949, green: 0.957, blue: 0.973, alpha: 1.0),
    ] as CFArray
    let bgGrad = CGGradient(colorsSpace: colorSpace, colors: bgColors, locations: [0.0, 1.0])!
    ctx.drawLinearGradient(bgGrad, start: CGPoint(x: 512, y: 64), end: CGPoint(x: 512, y: 960), options: [])

    ctx.setStrokeColor(CGColor(red: 0.580, green: 0.639, blue: 0.722, alpha: 0.35))
    ctx.setLineWidth(4)
    for y in [300.0, 440.0, 580.0, 720.0] {
        ctx.move(to: CGPoint(x: 168, y: y))
        ctx.addLine(to: CGPoint(x: 856, y: y))
    }
    ctx.strokePath()

    let points: [CGPoint] = [
        CGPoint(x: 168, y: 640),
        CGPoint(x: 260, y: 560),
        CGPoint(x: 350, y: 600),
        CGPoint(x: 445, y: 360),
        CGPoint(x: 540, y: 500),
        CGPoint(x: 635, y: 280),
        CGPoint(x: 730, y: 430),
        CGPoint(x: 856, y: 340),
    ]
    ctx.saveGState()
    let areaPath = CGMutablePath()
    areaPath.move(to: points[0])
    for pt in points.dropFirst() {
        areaPath.addLine(to: pt)
    }
    areaPath.addLine(to: CGPoint(x: 856, y: 720))
    areaPath.addLine(to: CGPoint(x: 168, y: 720))
    areaPath.closeSubpath()
    ctx.addPath(areaPath)
    ctx.clip()
    let areaColors = [
        CGColor(red: 0.000, green: 0.478, blue: 1.000, alpha: 0.24),
        CGColor(red: 0.000, green: 0.478, blue: 1.000, alpha: 0.02),
    ] as CFArray
    let areaGrad = CGGradient(colorsSpace: colorSpace, colors: areaColors, locations: [0.0, 1.0])!
    ctx.drawLinearGradient(areaGrad, start: CGPoint(x: 0, y: 280), end: CGPoint(x: 0, y: 720), options: [])
    ctx.restoreGState()

    ctx.saveGState()
    let wavePath = CGMutablePath()
    wavePath.move(to: points[0])
    for pt in points.dropFirst() {
        wavePath.addLine(to: pt)
    }
    let stroked = wavePath.copy(strokingWithWidth: 28, lineCap: .round, lineJoin: .round, miterLimit: 10)
    ctx.addPath(stroked)
    ctx.clip()
    let waveColors = [
        CGColor(red: 0.000, green: 0.478, blue: 1.000, alpha: 1.0),
        CGColor(red: 0.345, green: 0.337, blue: 0.839, alpha: 1.0),
        CGColor(red: 0.686, green: 0.322, blue: 0.871, alpha: 1.0),
    ] as CFArray
    let waveGrad = CGGradient(colorsSpace: colorSpace, colors: waveColors, locations: [0.0, 0.52, 1.0])!
    ctx.drawLinearGradient(waveGrad, start: CGPoint(x: 168, y: 0), end: CGPoint(x: 856, y: 0), options: [])
    ctx.restoreGState()

    ctx.setFillColor(CGColor(red: 0.345, green: 0.337, blue: 0.839, alpha: 1.0))
    ctx.fillEllipse(in: CGRect(x: 635 - 24, y: 280 - 24, width: 48, height: 48))
    ctx.setFillColor(CGColor(red: 1.0, green: 1.0, blue: 1.0, alpha: 1.0))
    ctx.fillEllipse(in: CGRect(x: 635 - 11, y: 280 - 11, width: 22, height: 22))

    let bars: [(CGFloat, CGFloat, CGColor)] = [
        (168, 144, CGColor(red: 0.000, green: 0.478, blue: 1.000, alpha: 1.0)),
        (336, 144, CGColor(red: 0.196, green: 0.678, blue: 0.902, alpha: 1.0)),
        (504, 144, CGColor(red: 0.686, green: 0.322, blue: 0.871, alpha: 1.0)),
        (672, 184, CGColor(red: 0.204, green: 0.780, blue: 0.349, alpha: 1.0)),
    ]
    for (x, w, color) in bars {
        let pill = CGPath(roundedRect: CGRect(x: x, y: 772, width: w, height: 36), cornerWidth: 18, cornerHeight: 18, transform: nil)
        ctx.setFillColor(color)
        ctx.addPath(pill)
        ctx.fillPath()
    }
    ctx.restoreGState()

    let rimRect = CGRect(x: 68, y: 68, width: 888, height: 888)
    let rimPath = CGPath(roundedRect: rimRect, cornerWidth: 201, cornerHeight: 201, transform: nil)
    ctx.setStrokeColor(CGColor(red: 0.059, green: 0.090, blue: 0.165, alpha: 0.10))
    ctx.setLineWidth(8)
    ctx.addPath(rimPath)
    ctx.strokePath()

    guard let image = ctx.makeImage() else {
        fatalError("Failed to render CGImage")
    }
    let rep = NSBitmapImageRep(cgImage: image)
    guard let pngData = rep.representation(using: .png, properties: [:]) else {
        fatalError("Failed to encode PNG")
    }
    return pngData
}

func appendU32BE(_ buf: inout Data, _ val: UInt32) {
    var be = val.bigEndian
    withUnsafeBytes(of: &be) { buf.append(contentsOf: $0) }
}

// Standard macOS ICNS PNG chunk types covering 16px..512px at 1x and 2x Retina scales.
let entries: [(String, Int)] = [
    ("icp4", 16),
    ("icp5", 32),
    ("ic11", 32),
    ("ic12", 64),
    ("ic07", 128),
    ("ic13", 256),
    ("ic08", 256),
    ("ic14", 512),
    ("ic09", 512),
    ("ic10", 1024),
]

var chunks = Data()
for (tag, px) in entries {
    let png = renderIconPng(pixels: px)
    chunks.append(tag.data(using: .ascii)!)
    appendU32BE(&chunks, UInt32(8 + png.count))
    chunks.append(png)
}

var icns = Data()
icns.append("icns".data(using: .ascii)!)
appendU32BE(&icns, UInt32(8 + chunks.count))
icns.append(chunks)
try icns.write(to: URL(fileURLWithPath: outPath))
SWIFT

cat > "${CONTENTS_DIR}/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>${APP_NAME}</string>
    <key>CFBundleIconFile</key>
    <string>${APP_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

DESIGNATED_REQ="designated => identifier \"${BUNDLE_ID}\""

echo "==> Ad-hoc signing ${APP_BUNDLE} (fixed designated requirement)..."
codesign --force --deep --sign - --requirements "=${DESIGNATED_REQ}" "${APP_BUNDLE}"
codesign --verify --deep --strict "${APP_BUNDLE}"

echo "==> Packaged successfully: ${APP_BUNDLE}"
