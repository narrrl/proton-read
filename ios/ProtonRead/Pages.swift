import CoreGraphics
import Foundation
import ImageIO

/// The message for the reader. The generated error type describes itself as source code.
func describe(_ error: Error) -> String {
    switch error {
    case let ReadError.Failed(detail): detail
    case let ReadError.Unsaved(detail): detail
    default: error.localizedDescription
    }
}

/// The most memory one decoded page may take.
private let pageBytes = 48.0 * 1024 * 1024

/// The size to decode an image at: inside the box, never over the memory limit,
/// and never enlarged unless it is a PDF, which has no pixels of its own.
func fitted(_ size: CGSize, in box: CGSize, enlarge: Bool = false) -> CGSize {
    guard size.width > 0, size.height > 0 else { return .zero }
    var scale = min(box.width / size.width, box.height / size.height)
    if !enlarge { scale = min(scale, 1) }
    let bytes = size.width * scale * size.height * scale * 4
    if bytes > pageBytes { scale *= (pageBytes / bytes).squareRoot() }
    return CGSize(width: max(1, (size.width * scale).rounded()), height: max(1, (size.height * scale).rounded()))
}

extension Frame {
    /// Draw this page to fit the box, in pixels. Blocking.
    func draw(in box: CGSize) throws -> CGImage {
        if let pdf { return try PdfDocuments.shared.render(pdf, index: Int(index), in: box) }
        return try decode(bytes, in: box)
    }
    func withoutBytes() -> Frame {
        var copy = self
        copy.bytes = Data()
        return copy
    }
}

func decode(_ data: Data, in box: CGSize) throws -> CGImage {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil),
          let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
          let w = props[kCGImagePropertyPixelWidth] as? Int, let h = props[kCGImagePropertyPixelHeight] as? Int
    else { throw AppError.message("This page is damaged or in a format iOS cannot show.") }
    // Orientations 5 to 8 lie on their side; the thumbnail below stands them up.
    let turned = (props[kCGImagePropertyOrientation] as? Int).map { $0 >= 5 } ?? false
    let size = fitted(turned ? CGSize(width: h, height: w) : CGSize(width: w, height: h), in: box)
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: Int(max(size.width, size.height)),
        kCGImageSourceShouldCacheImmediately: true,
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { throw AppError.message("This page is damaged or in a format iOS cannot show.") }
    return image
}

/// Counts and draws PDF pages, one document open at a time.
final class PdfDocuments: PdfPages, @unchecked Sendable {
    static let shared = PdfDocuments()
    private let lock = NSLock()
    private var open: (path: String, document: CGPDFDocument)?

    private func load(_ path: String) throws -> CGPDFDocument {
        guard let document = CGPDFDocument(URL(fileURLWithPath: path) as CFURL) else {
            throw ReadError.Failed(detail: "This PDF is damaged.")
        }
        guard document.isUnlocked || document.unlockWithPassword("") else {
            throw ReadError.Failed(detail: "This PDF is locked with a password.")
        }
        return document
    }

    func count(path: String) throws -> UInt32 { UInt32(try load(path).numberOfPages) }

    func render(_ path: String, index: Int, in box: CGSize) throws -> CGImage {
        lock.lock()
        defer { lock.unlock() }
        let document: CGPDFDocument
        if let open, open.path == path { document = open.document } else {
            document = try load(path)
            open = (path, document)
        }
        guard let page = document.page(at: index + 1) else {
            throw ReadError.Failed(detail: "This PDF page is damaged.")
        }
        let crop = page.getBoxRect(.cropBox)
        let sideways = page.rotationAngle % 180 != 0
        let natural = sideways ? CGSize(width: crop.height, height: crop.width) : crop.size
        let size = fitted(natural, in: box, enlarge: true)
        guard size.width > 0, let context = CGContext(
            data: nil, width: Int(size.width), height: Int(size.height), bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { throw ReadError.Failed(detail: "This PDF page is damaged.") }
        context.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        context.fill(CGRect(origin: .zero, size: size))
        context.interpolationQuality = .high
        // The drawing transform handles rotation but never enlarges, so scale first.
        context.scaleBy(x: size.width / natural.width, y: size.height / natural.height)
        context.concatenate(page.getDrawingTransform(.cropBox, rect: CGRect(origin: .zero, size: natural),
                                                     rotate: 0, preserveAspectRatio: true))
        context.drawPDFPage(page)
        guard let image = context.makeImage() else { throw ReadError.Failed(detail: "This PDF page is damaged.") }
        return image
    }

    func close() {
        lock.lock()
        open = nil
        lock.unlock()
    }
}
