import AppKit

/// Native AppKit 360-degree directional joystick control.
final class JoystickView: NSView {
    var onChange: ((Double, Double) -> Void)?

    private var knobOffset: CGPoint = .zero
    private var isDragging = false

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        let radius = min(bounds.width, bounds.height) * 0.44

        // Outer pad
        let padRect = CGRect(x: center.x - radius, y: center.y - radius, width: radius * 2, height: radius * 2)
        let padPath = NSBezierPath(ovalIn: padRect)
        NSColor(calibratedRed: 0.08, green: 0.12, blue: 0.20, alpha: 0.94).setFill()
        padPath.fill()
        NSColor(calibratedRed: 0.28, green: 0.36, blue: 0.48, alpha: 1.0).setStroke()
        padPath.lineWidth = 2
        padPath.stroke()

        // Inner dashed guide ring
        let innerR = radius * 0.56
        let innerPath = NSBezierPath(ovalIn: CGRect(x: center.x - innerR, y: center.y - innerR, width: innerR * 2, height: innerR * 2))
        innerPath.setLineDash([4, 4], count: 2, phase: 0)
        NSColor(calibratedWhite: 1.0, alpha: 0.25).setStroke()
        innerPath.lineWidth = 1
        innerPath.stroke()

        // Cardinal labels
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.boldSystemFont(ofSize: 10),
            .foregroundColor: NSColor(calibratedWhite: 0.78, alpha: 1.0),
        ]
        ("N" as NSString).draw(at: CGPoint(x: center.x - 4, y: center.y + radius - 16), withAttributes: attrs)
        ("S" as NSString).draw(at: CGPoint(x: center.x - 4, y: center.y - radius + 4), withAttributes: attrs)
        ("E" as NSString).draw(at: CGPoint(x: center.x + radius - 13, y: center.y - 6), withAttributes: attrs)
        ("W" as NSString).draw(at: CGPoint(x: center.x - radius + 5, y: center.y - 6), withAttributes: attrs)

        // Thumb knob
        let knobR: CGFloat = 18
        let knobCenter = CGPoint(x: center.x + knobOffset.x, y: center.y + knobOffset.y)
        let knobPath = NSBezierPath(ovalIn: CGRect(x: knobCenter.x - knobR, y: knobCenter.y - knobR, width: knobR * 2, height: knobR * 2))
        NSColor(calibratedRed: 0.01, green: 0.52, blue: 0.78, alpha: 1.0).setFill()
        knobPath.fill()
        NSColor.white.setStroke()
        knobPath.lineWidth = 2.5
        knobPath.stroke()
    }

    override func mouseDown(with event: NSEvent) {
        isDragging = true
        updateKnob(from: event)
    }

    override func mouseDragged(with event: NSEvent) {
        if isDragging { updateKnob(from: event) }
    }

    override func mouseUp(with event: NSEvent) {
        isDragging = false
        knobOffset = .zero
        needsDisplay = true
        onChange?(0, 0)
    }

    private func updateKnob(from event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        let maxR = min(bounds.width, bounds.height) * 0.44 - 18
        var dx = pt.x - center.x
        var dy = pt.y - center.y
        let dist = hypot(dx, dy)
        if dist > maxR && dist > 0 {
            dx = (dx / dist) * maxR
            dy = (dy / dist) * maxR
        }
        knobOffset = CGPoint(x: dx, y: dy)
        needsDisplay = true

        // AppKit Y-axis points UP (North = +dy, East = +dx)
        let angle = (atan2(dx, dy) * 180.0 / .pi + 360.0).truncatingRemainder(dividingBy: 360.0)
        let mag = min(1.0, Double(dist / maxR))
        onChange?(angle, mag)
    }
}
