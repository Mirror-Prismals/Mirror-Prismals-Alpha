import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let arguments = CommandLine.arguments
let sourceURL = URL(fileURLWithPath: arguments[1])
let destination = URL(fileURLWithPath: arguments[2], isDirectory: true)
guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil),
      let artwork = CGImageSourceCreateImageAtIndex(source, 0, nil),
      let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) else {
    fatalError("Could not read the Mac app icon")
}

// Ruby's desktop canvas reserves 1/12 on each side for the macOS icon margin.
// iOS supplies its own rounded mask, so render the ruby face edge to edge.
let mobileBounds = CGRect(x: Double(artwork.width) / 12,
                          y: Double(artwork.height) / 12,
                          width: Double(artwork.width) * 5 / 6,
                          height: Double(artwork.height) * 5 / 6).integral
guard let mobileArtwork = artwork.cropping(to: mobileBounds) else {
    fatalError("Could not crop the mobile app icon")
}

for size in arguments.dropFirst(3).compactMap(Int.init) {
    guard let context = CGContext(data: nil, width: size, height: size,
                                  bitsPerComponent: 8, bytesPerRow: 0, space: colorSpace,
                                  bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else {
        fatalError("Could not create an opaque iOS icon")
    }
    let bounds = CGRect(x: 0, y: 0, width: size, height: size)
    context.setFillColor(red: 0.07, green: 0.025, blue: 0.03, alpha: 1)
    context.fill(bounds)
    context.interpolationQuality = .high
    context.draw(mobileArtwork, in: bounds)

    let file = destination.appendingPathComponent("icon-\(size).png")
    guard let image = context.makeImage(),
          let output = CGImageDestinationCreateWithURL(file as CFURL, UTType.png.identifier as CFString, 1, nil) else {
        fatalError("Could not encode the iOS icon")
    }
    CGImageDestinationAddImage(output, image, nil)
    guard CGImageDestinationFinalize(output) else { fatalError("Could not write the iOS icon") }
}
