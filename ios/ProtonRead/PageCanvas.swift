import SwiftUI
import UIKit

/// Zoom the fitted page around the reader's fingers. A turn always needs a new tap at fit.
struct PageCanvas: UIViewRepresentable {
    let image: CGImage
    let label: String
    let tap: (CGFloat) -> Void
    /// A horizontal swipe at fit; true when the finger moved right.
    var swipe: ((Bool) -> Void)? = nil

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
        for direction in [UISwipeGestureRecognizer.Direction.left, .right] {
            let swipe = UISwipeGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.swipe(_:)))
            swipe.direction = direction
            swipe.delegate = context.coordinator
            view.addGestureRecognizer(swipe)
        }
        return view
    }

    func updateUIView(_ view: UIScrollView, context: Context) {
        let coordinator = context.coordinator
        coordinator.tap = tap
        coordinator.onSwipe = swipe
        if coordinator.artwork.image?.cgImage !== image {
            view.setZoomScale(1, animated: false)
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
        var onSwipe: ((Bool) -> Void)?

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

        private func center(_ scroll: UIScrollView) {
            let x = max(0, (size.width - artwork.frame.width) / 2)
            let y = max(0, (size.height - artwork.frame.height) / 2)
            scroll.contentInset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let scroll = gestureRecognizer.view as? UIScrollView else { return false }
            return scroll.zoomScale == 1 && !scroll.isZooming && !scroll.isZoomBouncing
        }

        @objc func swipe(_ gesture: UISwipeGestureRecognizer) {
            guard let scroll = gesture.view as? UIScrollView, scroll.zoomScale == 1 else { return }
            // A rightward drag exposes the left page. The reader applies RTL or LTR.
            if let onSwipe { onSwipe(gesture.direction == .right) } else { tap?(gesture.direction == .right ? 0 : 1) }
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
