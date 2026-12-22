import SwiftUI
import UIKit

/// Zoom the fitted page around the reader's fingers. A turn always needs a new tap at fit.
struct PageCanvas: UIViewRepresentable {
    let image: CGImage
    let label: String
    let tap: (CGFloat) -> Void
    /// A horizontal drag at fit: how far, how fast, and whether it ended.
    var drag: ((CGFloat, CGFloat, Bool) -> Void)? = nil
    /// The same page with more pixels, asked for once the reader zooms in.
    var sharper: (() async -> CGImage?)? = nil

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> UIScrollView {
        let view = UIScrollView()
        view.maximumZoomScale = 5
        view.contentInsetAdjustmentBehavior = .never
        view.delegate = context.coordinator
        let artwork = context.coordinator.artwork
        artwork.isAccessibilityElement = true
        artwork.contentMode = .scaleAspectFit
        view.addSubview(artwork)
        let single = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.single(_:)))
        let double = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.double(_:)))
        double.numberOfTapsRequired = 2
        single.require(toFail: double)
        view.addGestureRecognizer(single)
        view.addGestureRecognizer(double)
        let pan = UIPanGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.pan(_:)))
        pan.maximumNumberOfTouches = 1
        pan.delegate = context.coordinator
        view.addGestureRecognizer(pan)
        return view
    }

    func updateUIView(_ view: UIScrollView, context: Context) {
        let coordinator = context.coordinator
        coordinator.tap = tap
        coordinator.onDrag = drag
        coordinator.sharper = sharper
        if coordinator.base !== image {
            view.setZoomScale(1, animated: false)
            coordinator.base = image
            coordinator.artwork.image = UIImage(cgImage: image)
            coordinator.artwork.accessibilityLabel = label
            coordinator.size = .zero
        }
        coordinator.fit(view, to: view.bounds.size)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UIScrollView, context: Context) -> CGSize? {
        guard let width = proposal.width, let height = proposal.height else { return nil }
        let size = CGSize(width: width, height: height)
        context.coordinator.fit(uiView, to: size)
        return size
    }

    final class Coordinator: NSObject, UIScrollViewDelegate, UIGestureRecognizerDelegate {
        let artwork = UIImageView()
        var size = CGSize.zero
        var tap: ((CGFloat) -> Void)?
        var onDrag: ((CGFloat, CGFloat, Bool) -> Void)?
        var sharper: (() async -> CGImage?)?
        /// The image as given, before a sharper one took its place.
        var base: CGImage? { didSet { asked = false } }
        private var asked = false

        func fit(_ scroll: UIScrollView, to bounds: CGSize) {
            guard bounds != size, bounds.width > 0, bounds.height > 0,
                  let image = artwork.image else { return }
            size = bounds
            scroll.setZoomScale(1, animated: false)
            let factor = min(size.width / image.size.width, size.height / image.size.height)
            artwork.frame = CGRect(x: 0, y: 0, width: factor * image.size.width, height: factor * image.size.height)
            scroll.contentSize = artwork.frame.size
            center(scroll)
            scroll.contentOffset = CGPoint(x: -scroll.contentInset.left, y: -scroll.contentInset.top)
        }

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { artwork }
        func scrollViewDidZoom(_ scrollView: UIScrollView) { center(scrollView) }

        func scrollViewDidEndZooming(_ scrollView: UIScrollView, with view: UIView?, atScale scale: CGFloat) {
            guard scale > 1.2, !asked, let sharper, let base else { return }
            asked = true
            Task { @MainActor in
                // Same shape, more pixels: the frame and the zoom stay as they are.
                if let image = await sharper(), self.base === base { artwork.image = UIImage(cgImage: image) }
            }
        }

        private func center(_ scroll: UIScrollView) {
            let x = max(0, (size.width - artwork.frame.width) / 2)
            let y = max(0, (size.height - artwork.frame.height) / 2)
            scroll.contentInset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
        }

        /// Only a sideways drag that starts on an unzoomed page turns it.
        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            guard let pan = gestureRecognizer as? UIPanGestureRecognizer, let scroll = pan.view as? UIScrollView
            else { return true }
            let velocity = pan.velocity(in: scroll)
            return scroll.zoomScale == 1 && !scroll.isZooming && !scroll.isZoomBouncing
                && abs(velocity.x) > abs(velocity.y) * 1.5
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                               shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            other is UIPanGestureRecognizer
        }

        @objc func pan(_ gesture: UIPanGestureRecognizer) {
            // Measured against the window: the page itself moves with the finger.
            let x = gesture.translation(in: gesture.view?.window).x
            switch gesture.state {
            case .changed: onDrag?(x, 0, false)
            case .ended: onDrag?(x, gesture.velocity(in: gesture.view?.window).x, true)
            case .cancelled, .failed: onDrag?(0, 0, true)
            default: break
            }
        }

        @objc func single(_ gesture: UITapGestureRecognizer) {
            guard let scroll = gesture.view as? UIScrollView, scroll.zoomScale == 1, size.width > 0 else { return }
            tap?((gesture.location(in: scroll).x - scroll.bounds.minX) / size.width)
        }

        @objc func double(_ gesture: UITapGestureRecognizer) {
            guard let scroll = gesture.view as? UIScrollView else { return }
            if scroll.zoomScale > 1 {
                scroll.setZoomScale(1, animated: true)
            } else {
                let point = gesture.location(in: artwork)
                let w = size.width / 2.5
                let h = size.height / 2.5
                scroll.zoom(to: CGRect(x: point.x - w/2, y: point.y - h/2, width: w, height: h), animated: true)
            }
        }
    }
}
