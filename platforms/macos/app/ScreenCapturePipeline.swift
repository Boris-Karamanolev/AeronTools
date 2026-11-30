import Foundation
import ScreenCaptureKit
import CoreMedia
import CoreImage
import CoreGraphics
import AppKit

// MARK: - Real-Time ScreenCaptureKit JPEG Frame Pipeline

nonisolated final class ScreenCapturePipeline: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    private(set) var targetDisplayID: CGDirectDisplayID
    private(set) var width: Int
    private(set) var height: Int
    private(set) var fps: Int

    private let sampleQueue = DispatchQueue(label: "com.aeronlabs.aerontools.capture", qos: .userInteractive)
    private let ciContext = CIContext(options: [
        .useSoftwareRenderer: false,
        .cacheIntermediates: false,
        .priorityRequestLow: false
    ])
    private let rgbColorSpace = CGColorSpaceCreateDeviceRGB()

    /// Guards everything below it: `start` and `stop` run in async contexts, frames arrive on `sampleQueue`,
    /// and the web server asks for the latest frame on its own queue.
    private let frameLock = NSLock()
    private var stream: SCStream?
    private var _jpegQuality: Double
    private var latestJPEGData: Data?
    /// The newest captured frame when it hasn't been encoded yet because nobody was watching.
    /// Holding one buffer from the stream's pool (depth 3) is safe; it's replaced by each new frame.
    private var pendingPixelBuffer: CVPixelBuffer?
    private var lastEncodedByteCount: Int = 0
    private var frameCounter: UInt64 = 0
    private var lastFPSWindowStart: CFAbsoluteTime = CFAbsoluteTimeGetCurrent()
    private var framesInWindow: Int = 0
    private var measuredFPS: Double = 0

    /// What the pipeline reports and asks while it runs. Fixed when it is created, so the capture queue
    /// can call them without a lock.
    struct Callbacks: Sendable {
        /// Invoked immediately on `sampleQueue` whenever a new JPEG frame is encoded.
        var onEncodedFrame: (@Sendable (Data, UInt64) -> Void)?
        /// Returns `true` while a browser is watching. With no viewers, frames are kept raw and only encoded
        /// when one is requested, so an idle session costs almost nothing.
        var hasActiveViewers: (@Sendable () -> Bool)?
        /// Returns `true` when the local macOS Settings window preview is visible and needs a `CGImage`.
        var shouldGeneratePreview: (@Sendable () -> Bool)?
        /// Invoked periodically (~0.75s) with telemetry and an optional downscaled preview `CGImage`.
        var onPreviewFrame: (@Sendable (CGImage?, Double, Int) -> Void)?
        /// The system ended the capture on its own: the display went away, the user stopped the
        /// recording from the menu bar, or the capture failed. Not called for `stop()`. The pipeline
        /// keeps serving its last frame but will never produce another.
        var onCaptureStopped: (@Sendable (ScreenCapturePipeline, String) -> Void)?
    }

    private let callbacks: Callbacks

    var jpegQuality: Double {
        get {
            frameLock.lock()
            defer { frameLock.unlock() }
            return _jpegQuality
        }
        set {
            frameLock.lock()
            _jpegQuality = min(0.95, max(0.30, newValue))
            frameLock.unlock()
        }
    }

    init(
        targetDisplayID: CGDirectDisplayID,
        width: Int,
        height: Int,
        fps: Int,
        jpegQuality: Double,
        callbacks: Callbacks = Callbacks()
    ) {
        self.callbacks = callbacks
        self.targetDisplayID = targetDisplayID
        self.width = width
        self.height = height
        self.fps = fps
        self._jpegQuality = min(0.95, max(0.30, jpegQuality))
        super.init()

        // Seed with an initial diagnostic test-pattern frame so browser clients immediately render
        // even before the first window movement or ScreenCaptureKit callback arrives.
        self.latestJPEGData = Self.generateStandbyJPEG(width: width, height: height)
        self.frameCounter = 1
    }

    /// The newest frame as JPEG. A frame captured while nobody was watching is encoded here on demand,
    /// so a viewer that connects while the screen is static still gets the current picture.
    func latestFrame() -> (data: Data?, index: UInt64) {
        frameLock.lock()
        guard let pending = pendingPixelBuffer else {
            defer { frameLock.unlock() }
            return (latestJPEGData, frameCounter)
        }
        let index = frameCounter
        let quality = _jpegQuality
        frameLock.unlock()

        guard let jpegData = encodeJPEG(CIImage(cvPixelBuffer: pending), quality: quality) else {
            return latestFrameWithoutEncoding()
        }

        frameLock.lock()
        // A newer frame may have arrived while encoding; only store this one if it's still the latest.
        if pendingPixelBuffer === pending {
            pendingPixelBuffer = nil
            latestJPEGData = jpegData
            lastEncodedByteCount = jpegData.count
        }
        frameLock.unlock()
        return (jpegData, index)
    }

    private func latestFrameWithoutEncoding() -> (data: Data?, index: UInt64) {
        frameLock.lock()
        defer { frameLock.unlock() }
        return (latestJPEGData, frameCounter)
    }

    private func encodeJPEG(_ image: CIImage, quality: Double) -> Data? {
        ciContext.jpegRepresentation(
            of: image,
            colorSpace: rgbColorSpace,
            options: [kCGImageDestinationLossyCompressionQuality as CIImageRepresentationOption: quality]
        )
    }

    func start() async throws {
        // Virtual displays created via CGVirtualDisplay can take ~150-500ms to appear in SCShareableContent.
        var matchedDisplay: SCDisplay?
        for attempt in 1...12 {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            if let exact = content.displays.first(where: { $0.displayID == targetDisplayID }) {
                matchedDisplay = exact
                break
            }
            try? await Task.sleep(nanoseconds: UInt64(attempt) * 60_000_000)
        }

        guard let scDisplay = matchedDisplay else {
            throw NSError(
                domain: "ScreenCapturePipeline",
                code: -1,
                userInfo: [NSLocalizedDescriptionKey: "Display \(targetDisplayID) not found in SCShareableContent. Check Screen Recording permission."]
            )
        }

        let filter = SCContentFilter(display: scDisplay, excludingWindows: [])
        let config = SCStreamConfiguration()
        config.width = width
        config.height = height
        config.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(max(10, min(60, fps))))
        // Hardware 4:2:0 bi-planar full-range YpCbCr cuts memory bandwidth by >60% vs 32BGRA
        // and feeds directly into hardware-accelerated JPEG compression.
        config.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        config.showsCursor = true
        config.queueDepth = 3

        let newStream = SCStream(filter: filter, configuration: config, delegate: self)
        try newStream.addStreamOutput(self, type: .screen, sampleHandlerQueue: sampleQueue)
        // Known before it starts, so a capture that dies right after starting is still recognised as ours.
        setStream(newStream)
        do {
            try await newStream.startCapture()
        } catch {
            _ = forgetStream(newStream)
            throw error
        }
    }

    func stop() async {
        if let activeStream = takeStream() {
            try? await activeStream.stopCapture()
        }
        // A frame delivered while the capture was stopping may have been held again.
        frameLock.withLock { pendingPixelBuffer = nil }
    }

    // Synchronous, so the lock is never held across an await.

    private func setStream(_ newStream: SCStream) {
        frameLock.withLock { stream = newStream }
    }

    /// Hands back the running stream and forgets it, returning the held capture buffer to the stream's pool.
    private func takeStream() -> SCStream? {
        frameLock.withLock {
            let active = stream
            stream = nil
            pendingPixelBuffer = nil
            return active
        }
    }

    /// Forgets `candidate` if it is the running stream. False when it was already stopped or replaced.
    private func forgetStream(_ candidate: SCStream) -> Bool {
        frameLock.withLock {
            guard stream === candidate else { return false }
            stream = nil
            pendingPixelBuffer = nil
            return true
        }
    }

    // MARK: - SCStreamOutput

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of outputType: SCStreamOutputType) {
        guard outputType == .screen,
              sampleBuffer.isValid,
              let imageBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else {
            return
        }

        // Skip idle, blank, or suspended frames where WindowServer reports no screen changes.
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
           let statusRaw = attachments.first?[.status] as? Int,
           let status = SCFrameStatus(rawValue: statusRaw),
           status != .complete {
            return
        }

        let ciImage = CIImage(cvPixelBuffer: imageBuffer)

        // JPEG encoding is the expensive part, so skip it entirely while no browser is watching.
        var jpegData: Data?
        if callbacks.hasActiveViewers?() ?? true {
            guard let encoded = encodeJPEG(ciImage, quality: self.jpegQuality) else { return }
            jpegData = encoded
        }

        let now = CFAbsoluteTimeGetCurrent()
        var shouldUpdateTelemetry = false
        var currentFPS: Double = 0
        let newIndex: UInt64
        let byteCount: Int

        frameLock.lock()
        if let jpegData {
            latestJPEGData = jpegData
            lastEncodedByteCount = jpegData.count
            pendingPixelBuffer = nil
        } else {
            pendingPixelBuffer = imageBuffer
        }
        byteCount = lastEncodedByteCount
        frameCounter &+= 1
        newIndex = frameCounter
        framesInWindow += 1
        let elapsed = now - lastFPSWindowStart
        if elapsed >= 0.75 {
            measuredFPS = Double(framesInWindow) / elapsed
            currentFPS = measuredFPS
            framesInWindow = 0
            lastFPSWindowStart = now
            shouldUpdateTelemetry = true
        } else {
            currentFPS = measuredFPS
        }
        frameLock.unlock()

        // Wake any long-polling or MJPEG clients immediately without waiting for a poll timer.
        if let jpegData {
            callbacks.onEncodedFrame?(jpegData, newIndex)
        }

        if shouldUpdateTelemetry {
            var previewCG: CGImage?
            if callbacks.shouldGeneratePreview?() ?? false {
                let extent = ciImage.extent
                let maxPreviewWidth: CGFloat = 224.0
                let scaleFactor = extent.width > maxPreviewWidth ? (maxPreviewWidth / extent.width) : 1.0
                let thumbCI = scaleFactor < 1.0
                    ? ciImage.transformed(by: CGAffineTransform(scaleX: scaleFactor, y: scaleFactor))
                    : ciImage
                previewCG = ciContext.createCGImage(thumbCI, from: thumbCI.extent)
            }
            callbacks.onPreviewFrame?(previewCG, currentFPS, byteCount)
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        // A stream that `stop()` took, or that failed to start, is not news to anyone.
        guard forgetStream(stream) else { return }
        callbacks.onCaptureStopped?(self, error.localizedDescription)
    }

    // MARK: - Standby / Diagnostic Frame Generator

    static func generateStandbyJPEG(width: Int, height: Int) -> Data? {
        let w = max(640, min(1920, width))
        let h = max(400, min(1200, height))
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: nil,
            width: w,
            height: h,
            bitsPerComponent: 8,
            bytesPerRow: w * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        ) else {
            return nil
        }

        // Deep slate background
        ctx.setFillColor(CGColor(red: 0.06, green: 0.08, blue: 0.12, alpha: 1.0))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))

        // Subtle alignment grid for Tesla / iPad viewport verification
        ctx.setStrokeColor(CGColor(red: 0.16, green: 0.22, blue: 0.32, alpha: 0.55))
        ctx.setLineWidth(1.0)
        let step = 80
        for x in stride(from: 0, to: w, by: step) {
            ctx.move(to: CGPoint(x: x, y: 0))
            ctx.addLine(to: CGPoint(x: x, y: h))
        }
        for y in stride(from: 0, to: h, by: step) {
            ctx.move(to: CGPoint(x: 0, y: y))
            ctx.addLine(to: CGPoint(x: w, y: y))
        }
        ctx.strokePath()

        // Border accent frame
        ctx.setStrokeColor(CGColor(red: 0.20, green: 0.58, blue: 0.98, alpha: 0.85))
        ctx.setLineWidth(4.0)
        ctx.stroke(CGRect(x: 12, y: 12, width: w - 24, height: h - 24))

        guard let cgImage = ctx.makeImage() else { return nil }
        return CIContext().jpegRepresentation(
            of: CIImage(cgImage: cgImage),
            colorSpace: colorSpace,
            options: [kCGImageDestinationLossyCompressionQuality as CIImageRepresentationOption: 0.8]
        )
    }
}
