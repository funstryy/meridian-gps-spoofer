import AppKit
import MapKit

enum AppMode: Int {
    case teleport = 0
    case jump = 1
    case twoSpot = 2
    case multiSpot = 3
    case drawRoute = 4
    case joystick = 5
}

final class MainWindowController: NSWindowController, MKMapViewDelegate {
    private let bridge = RustEngineBridge()
    private var tickTimer: Timer?
    private var lastState: FullStateDTO?
    private var activeMode: AppMode = .teleport
    private var useMPH = true
    private var drawFreehand = true
    private var isSketching = false

    private var draftCoords: [CLLocationCoordinate2D] = []
    private var pendingTeleport: CLLocationCoordinate2D?

    // Map & overlays
    private let mapView = MKMapView()
    private let gpsAnnotation = MKPointAnnotation()
    private var activeRouteOverlay: MKPolyline?
    private var draftRouteOverlay: MKPolyline?

    // Top controls
    private let searchField = NSSearchField()
    private let modeControl = NSSegmentedControl(labels: ["Teleport", "Jump", "Two-Spot", "Multi-Spot", "Draw Route", "360° Joystick"], trackingMode: .selectOne, target: nil, action: nil)
    private let layerControl = NSSegmentedControl(labels: ["Standard", "Satellite", "Hybrid", "Flyover"], trackingMode: .selectOne, target: nil, action: nil)
    private let unitControl = NSSegmentedControl(labels: ["MPH", "KM/H"], trackingMode: .selectOne, target: nil, action: nil)

    // HUD & Draw Toolbar
    private let hudLabel = NSTextField(labelWithString: "SPOOFING ACTIVE · 37.8087° N, 122.4098° W · 0.0 mph")
    private let cooldownBanner = NSTextField(labelWithString: "")
    private let drawBar = NSStackView()
    private let drawStatsLabel = NSTextField(labelWithString: "0 pts · 0 ft")
    private let drawToolControl = NSSegmentedControl(labels: ["Freehand", "Line Tool"], trackingMode: .selectOne, target: nil, action: nil)
    private let joystickContainer = NSView()
    private let joystickView = JoystickView(frame: CGRect(x: 10, y: 34, width: 150, height: 150))
    private let cruiseCheck = NSButton(checkboxWithTitle: "Cruise Lock", target: nil, action: nil)

    // Sidebar controls
    private let speedSlider = NSSlider(value: 6.7, minValue: 2.2, maxValue: 74.6, target: nil, action: nil)
    private let speedValueLabel = NSTextField(labelWithString: "6.7 mph")
    private let profilePopup = NSPopUpButton()
    private let loopPopup = NSPopUpButton()
    private let loopCountField = NSTextField(string: "3")
    private let realisticCheck = NSButton(checkboxWithTitle: "Realistic Mode (±30% every 5s)", target: nil, action: nil)
    private let fluctuationCheck = NSButton(checkboxWithTitle: "Fluctuation Mode (stationary drift)", target: nil, action: nil)
    private let cooldownCheck = NSButton(checkboxWithTitle: "Cooldown Timer Warning", target: nil, action: nil)
    private let progressIndicator = NSProgressIndicator()
    private let progressLabel = NSTextField(labelWithString: "Idle")
    private let devicesStack = NSStackView()
    private let bleRelayCheck = NSButton(checkboxWithTitle: "Android → Multi-iPhone BLE Relay (0x1819)", target: nil, action: nil)
    private let favoritesStack = NSStackView()

    init() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1320, height: 820),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Meridian GPS Spoofer by Cashout PT. 5"
        window.center()
        super.init(window: window)
        setupUI()
        loadInitialState()
        startEngineLoop()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    deinit {
        tickTimer?.invalidate()
    }

    private func setupUI() {
        guard let content = window?.contentView else { return }

        // Top Command Bar
        let topBar = NSStackView()
        topBar.orientation = .horizontal
        topBar.spacing = 10
        topBar.edgeInsets = NSEdgeInsets(top: 8, left: 12, bottom: 8, right: 12)
        topBar.translatesAutoresizingMaskIntoConstraints = false

        searchField.placeholderString = "Search city or lat, lng..."
        searchField.target = self
        searchField.action = #selector(onSearchSubmit)
        searchField.widthAnchor.constraint(equalToConstant: 230).isActive = true

        modeControl.selectedSegment = 0
        modeControl.target = self
        modeControl.action = #selector(onModeChanged)

        unitControl.selectedSegment = 0
        unitControl.target = self
        unitControl.action = #selector(onUnitChanged)

        let resetBtn = NSButton(title: "Instant Reset", target: self, action: #selector(onInstantReset))
        resetBtn.bezelStyle = .rounded
        resetBtn.contentTintColor = .systemRed

        topBar.addArrangedSubview(searchField)
        topBar.addArrangedSubview(modeControl)
        topBar.addArrangedSubview(unitControl)
        topBar.addArrangedSubview(resetBtn)

        // Split: Native MapKit (left) + Native Inspector Sidebar (right)
        let bodySplit = NSStackView()
        bodySplit.orientation = .horizontal
        bodySplit.spacing = 0
        bodySplit.translatesAutoresizingMaskIntoConstraints = false

        // Map Container
        let mapContainer = NSView()
        mapContainer.translatesAutoresizingMaskIntoConstraints = false

        mapView.translatesAutoresizingMaskIntoConstraints = false
        mapView.delegate = self
        mapView.showsCompass = true
        mapView.showsScale = true
        mapView.showsZoomControls = true
        mapView.mapType = .hybrid
        gpsAnnotation.title = "Meridian GPS"
        mapView.addAnnotation(gpsAnnotation)

        let clickRec = NSClickGestureRecognizer(target: self, action: #selector(onMapClick(_:)))
        mapView.addGestureRecognizer(clickRec)
        let panRec = NSPanGestureRecognizer(target: self, action: #selector(onMapDrag(_:)))
        mapView.addGestureRecognizer(panRec)

        mapContainer.addSubview(mapView)

        // HUD Overlay
        hudLabel.translatesAutoresizingMaskIntoConstraints = false
        hudLabel.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .semibold)
        hudLabel.textColor = .white
        hudLabel.drawsBackground = true
        hudLabel.backgroundColor = NSColor(calibratedRed: 0.06, green: 0.09, blue: 0.16, alpha: 0.88)
        hudLabel.isBezeled = false
        hudLabel.lineBreakMode = .byTruncatingTail
        mapContainer.addSubview(hudLabel)

        // Layer Switcher Overlay
        layerControl.selectedSegment = 2 // Hybrid by default for rich satellite + roads
        layerControl.target = self
        layerControl.action = #selector(onLayerChanged)
        layerControl.translatesAutoresizingMaskIntoConstraints = false
        mapContainer.addSubview(layerControl)

        // Cooldown Banner
        cooldownBanner.translatesAutoresizingMaskIntoConstraints = false
        cooldownBanner.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .bold)
        cooldownBanner.textColor = .white
        cooldownBanner.drawsBackground = true
        cooldownBanner.backgroundColor = NSColor.systemRed.withAlphaComponent(0.92)
        cooldownBanner.isHidden = true
        mapContainer.addSubview(cooldownBanner)

        // Draw Toolbar
        drawBar.orientation = .horizontal
        drawBar.spacing = 8
        drawBar.translatesAutoresizingMaskIntoConstraints = false
        drawBar.wantsLayer = true
        drawBar.layer?.backgroundColor = NSColor(calibratedWhite: 0.98, alpha: 0.95).cgColor
        drawBar.layer?.cornerRadius = 8
        drawBar.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        drawBar.isHidden = true

        drawToolControl.selectedSegment = 0
        drawToolControl.target = self
        drawToolControl.action = #selector(onDrawToolChanged)
        drawBar.addArrangedSubview(drawToolControl)
        drawBar.addArrangedSubview(NSButton(title: "Undo", target: self, action: #selector(onDrawUndo)))
        drawBar.addArrangedSubview(NSButton(title: "Smooth", target: self, action: #selector(onDrawSmooth)))
        drawBar.addArrangedSubview(NSButton(title: "Reverse", target: self, action: #selector(onDrawReverse)))
        drawBar.addArrangedSubview(NSButton(title: "Close Loop", target: self, action: #selector(onDrawClose)))
        drawBar.addArrangedSubview(NSButton(title: "Clear", target: self, action: #selector(onClearDraft)))
        drawStatsLabel.font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .bold)
        drawBar.addArrangedSubview(drawStatsLabel)
        mapContainer.addSubview(drawBar)

        // Bottom Map Action Button
        let startActionBtn = NSButton(title: "Execute / Start Route", target: self, action: #selector(onPrimaryAction))
        startActionBtn.bezelStyle = .rounded
        startActionBtn.translatesAutoresizingMaskIntoConstraints = false
        mapContainer.addSubview(startActionBtn)

        // Floating 360° Joystick
        joystickContainer.translatesAutoresizingMaskIntoConstraints = false
        joystickContainer.wantsLayer = true
        joystickContainer.layer?.backgroundColor = NSColor(calibratedRed: 0.06, green: 0.09, blue: 0.16, alpha: 0.90).cgColor
        joystickContainer.layer?.cornerRadius = 14
        joystickContainer.isHidden = true
        joystickView.onChange = { [weak self] angle, mag in
            guard let self else { return }
            self.lastState = self.bridge.updateJoystick(angleDeg: angle, magnitude: mag)
        }
        cruiseCheck.frame = CGRect(x: 16, y: 8, width: 140, height: 20)
        cruiseCheck.target = self
        cruiseCheck.action = #selector(onCruiseToggle)
        joystickContainer.addSubview(joystickView)
        joystickContainer.addSubview(cruiseCheck)
        mapContainer.addSubview(joystickContainer)

        // Right Tabbed Inspector Sidebar
        let sidebar = buildSidebar()
        sidebar.widthAnchor.constraint(equalToConstant: 360).isActive = true

        bodySplit.addArrangedSubview(mapContainer)
        bodySplit.addArrangedSubview(sidebar)

        content.addSubview(topBar)
        content.addSubview(bodySplit)

        NSLayoutConstraint.activate([
            topBar.topAnchor.constraint(equalTo: content.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: content.trailingAnchor),

            bodySplit.topAnchor.constraint(equalTo: topBar.bottomAnchor),
            bodySplit.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            bodySplit.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            bodySplit.bottomAnchor.constraint(equalTo: content.bottomAnchor),

            mapView.topAnchor.constraint(equalTo: mapContainer.topAnchor),
            mapView.leadingAnchor.constraint(equalTo: mapContainer.leadingAnchor),
            mapView.trailingAnchor.constraint(equalTo: mapContainer.trailingAnchor),
            mapView.bottomAnchor.constraint(equalTo: mapContainer.bottomAnchor),

            hudLabel.topAnchor.constraint(equalTo: mapContainer.topAnchor, constant: 12),
            hudLabel.leadingAnchor.constraint(equalTo: mapContainer.leadingAnchor, constant: 12),

            layerControl.topAnchor.constraint(equalTo: mapContainer.topAnchor, constant: 12),
            layerControl.trailingAnchor.constraint(equalTo: mapContainer.trailingAnchor, constant: -12),

            cooldownBanner.topAnchor.constraint(equalTo: hudLabel.bottomAnchor, constant: 8),
            cooldownBanner.leadingAnchor.constraint(equalTo: mapContainer.leadingAnchor, constant: 12),

            drawBar.bottomAnchor.constraint(equalTo: startActionBtn.topAnchor, constant: -10),
            drawBar.centerXAnchor.constraint(equalTo: mapContainer.centerXAnchor),

            startActionBtn.bottomAnchor.constraint(equalTo: mapContainer.bottomAnchor, constant: -14),
            startActionBtn.centerXAnchor.constraint(equalTo: mapContainer.centerXAnchor),

            joystickContainer.trailingAnchor.constraint(equalTo: mapContainer.trailingAnchor, constant: -16),
            joystickContainer.bottomAnchor.constraint(equalTo: mapContainer.bottomAnchor, constant: -16),
            joystickContainer.widthAnchor.constraint(equalToConstant: 170),
            joystickContainer.heightAnchor.constraint(equalToConstant: 196),
        ])
    }

    private func buildSidebar() -> NSTabView {
        let tabs = NSTabView()
        tabs.translatesAutoresizingMaskIntoConstraints = false

        // Tab 1: Controls
        let controlsItem = NSTabViewItem(identifier: "controls")
        controlsItem.label = "Controls"
        let ctrlStack = NSStackView()
        ctrlStack.orientation = .vertical
        ctrlStack.alignment = .leading
        ctrlStack.spacing = 10
        ctrlStack.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)

        speedSlider.target = self
        speedSlider.action = #selector(onSpeedSliderChanged)
        speedValueLabel.font = NSFont.monospacedSystemFont(ofSize: 13, weight: .bold)

        let speedHead = NSStackView(views: [NSTextField(labelWithString: "Dynamic Speed"), speedValueLabel])
        speedHead.orientation = .horizontal
        ctrlStack.addArrangedSubview(speedHead)
        ctrlStack.addArrangedSubview(speedSlider)

        let presetsRow = NSStackView()
        presetsRow.orientation = .horizontal
        presetsRow.spacing = 4
        for (title, kmh) in [("Walk", 5.0), ("Jog", 9.7), ("Bike", 19.3), ("City", 56.3), ("Hwy", 112.7)] {
            let b = NSButton(title: title, target: self, action: #selector(onPresetSpeed(_:)))
            b.tag = Int(kmh * 10)
            b.bezelStyle = .rounded
            presetsRow.addArrangedSubview(b)
        }
        ctrlStack.addArrangedSubview(presetsRow)

        profilePopup.addItems(withTitles: ["walking", "cycling", "driving"])
        loopPopup.addItems(withTitles: ["once", "repeat", "round_trip", "circle", "infinite"])
        ctrlStack.addArrangedSubview(NSTextField(labelWithString: "Travel Profile & Loop Mode"))
        ctrlStack.addArrangedSubview(NSStackView(views: [profilePopup, loopPopup, loopCountField]))

        progressIndicator.isIndeterminate = false
        progressIndicator.minValue = 0
        progressIndicator.maxValue = 100
        ctrlStack.addArrangedSubview(progressLabel)
        ctrlStack.addArrangedSubview(progressIndicator)

        let playRow = NSStackView(views: [
            NSButton(title: "Pause / Resume", target: self, action: #selector(onPauseResume)),
            NSButton(title: "Stop", target: self, action: #selector(onStopRoute)),
            NSButton(title: "Prev Jump", target: self, action: #selector(onJumpPrev)),
            NSButton(title: "Next Jump", target: self, action: #selector(onJumpNext)),
        ])
        ctrlStack.addArrangedSubview(playRow)

        realisticCheck.state = .on
        realisticCheck.target = self
        realisticCheck.action = #selector(onRealismToggle)
        fluctuationCheck.state = .on
        fluctuationCheck.target = self
        fluctuationCheck.action = #selector(onRealismToggle)
        cooldownCheck.state = .on
        cooldownCheck.target = self
        cooldownCheck.action = #selector(onRealismToggle)
        ctrlStack.addArrangedSubview(realisticCheck)
        ctrlStack.addArrangedSubview(fluctuationCheck)
        ctrlStack.addArrangedSubview(cooldownCheck)
        controlsItem.view = ctrlStack

        // Tab 2: Devices (up to 10)
        let devItem = NSTabViewItem(identifier: "devices")
        devItem.label = "Devices (10)"
        let devTab = NSStackView()
        devTab.orientation = .vertical
        devTab.alignment = .leading
        devTab.spacing = 10
        devTab.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)

        let scanBtn = NSButton(title: "Scan USB / Wi-Fi Devices", target: self, action: #selector(onScanDevices))
        bleRelayCheck.state = .on
        bleRelayCheck.target = self
        bleRelayCheck.action = #selector(onBleRelayToggle)
        devicesStack.orientation = .vertical
        devicesStack.alignment = .leading
        devicesStack.spacing = 6

        devTab.addArrangedSubview(scanBtn)
        devTab.addArrangedSubview(bleRelayCheck)
        devTab.addArrangedSubview(devicesStack)
        devItem.view = devTab

        // Tab 3: Routes & GPX
        let gpxItem = NSTabViewItem(identifier: "routes")
        gpxItem.label = "Routes & GPX"
        let gpxTab = NSStackView()
        gpxTab.orientation = .vertical
        gpxTab.alignment = .leading
        gpxTab.spacing = 10
        gpxTab.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
        gpxTab.addArrangedSubview(NSStackView(views: [
            NSButton(title: "Import .GPX", target: self, action: #selector(onImportGPX)),
            NSButton(title: "Export .GPX", target: self, action: #selector(onExportGPX)),
            NSButton(title: "★ Save Spot", target: self, action: #selector(onSaveFavorite)),
        ]))
        favoritesStack.orientation = .vertical
        favoritesStack.alignment = .leading
        favoritesStack.spacing = 6
        gpxTab.addArrangedSubview(NSTextField(labelWithString: "Favorite Spots"))
        gpxTab.addArrangedSubview(favoritesStack)
        gpxItem.view = gpxTab

        tabs.addTabViewItem(controlsItem)
        tabs.addTabViewItem(devItem)
        tabs.addTabViewItem(gpxItem)
        return tabs
    }

    private func loadInitialState() {
        if let state = bridge.getState() {
            applyState(state, recenter: true)
        }
    }

    private func startEngineLoop() {
        tickTimer = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.bridge.tick(dt: 0.05)
            if let telemetry = self.bridge.getTelemetry() {
                self.applyTelemetry(telemetry)
            }
        }
    }

    private func applyState(_ state: FullStateDTO, recenter: Bool = false) {
        lastState = state
        applyTelemetry(state)
        rebuildDeviceList(state.fleet)
        if let store = state.store {
            rebuildFavoritesList(store)
        }
        if recenter {
            let region = MKCoordinateRegion(center: state.simulation.position.clCoordinate, latitudinalMeters: 1200, longitudinalMeters: 1200)
            mapView.setRegion(region, animated: true)
        }
    }

    private func applyTelemetry(_ state: FullStateDTO) {
        let sim = state.simulation
        gpsAnnotation.coordinate = sim.position.clCoordinate

        let spd = useMPH ? sim.effective_speed_kmh * 0.621371 : sim.effective_speed_kmh
        let unitStr = useMPH ? "mph" : "km/h"
        let status = sim.spoofing_active ? (sim.running ? "SIMULATING" : "SPOOFING ACTIVE") : "REAL GPS (RESET)"
        hudLabel.stringValue = " \(status) · \(String(format: "%.5f, %.5f", sim.position.lat, sim.position.lng)) · \(String(format: "%.1f", spd)) \(unitStr) · Fleet \(state.fleet.active_count)/\(state.fleet.max_devices) "

        progressIndicator.doubleValue = sim.progress_pct
        progressLabel.stringValue = sim.total_distance_m > 0
            ? String(format: "%.0f%% · ETA %02d:%02d", sim.progress_pct, sim.eta_seconds / 60, sim.eta_seconds % 60)
            : (sim.running ? "Joystick Moving" : "Idle")

        if sim.cooldown.enabled && sim.cooldown.remaining_s > 0 {
            cooldownBanner.isHidden = false
            cooldownBanner.stringValue = String(format: " COOLDOWN %02d:%02d — Wait before game actions ", sim.cooldown.remaining_s / 60, sim.cooldown.remaining_s % 60)
        } else {
            cooldownBanner.isHidden = true
        }

        if sim.effective_path.count >= 2 {
            let coords = sim.effective_path.map { $0.clCoordinate }
            if let old = activeRouteOverlay { mapView.removeOverlay(old) }
            let poly = MKPolyline(coordinates: coords, count: coords.count)
            poly.title = "active"
            activeRouteOverlay = poly
            mapView.addOverlay(poly)
        }
    }

    private func rebuildDeviceList(_ fleet: FleetDTO) {
        devicesStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        bleRelayCheck.state = fleet.ble_relay_active ? .on : .off
        for dev in fleet.devices {
            let chk = NSButton(checkboxWithTitle: "\(dev.name) [\(dev.transport.uppercased())] · \(dev.battery_pct)%", target: self, action: #selector(onDeviceToggle(_:)))
            chk.state = dev.selected ? .on : .off
            chk.identifier = NSUserInterfaceItemIdentifier(dev.id)
            devicesStack.addArrangedSubview(chk)
        }
    }

    private func rebuildFavoritesList(_ store: StoreDTO) {
        favoritesStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for fav in store.favorites.prefix(10) {
            let btn = NSButton(title: "★ \(fav.name)", target: self, action: #selector(onFavoriteClicked(_:)))
            btn.bezelStyle = .rounded
            btn.identifier = NSUserInterfaceItemIdentifier("\(fav.coord.lat),\(fav.coord.lng)|\(fav.name)")
            favoritesStack.addArrangedSubview(btn)
        }
    }

    private func refreshDraftOverlay() {
        if let old = draftRouteOverlay { mapView.removeOverlay(old) }
        if draftCoords.count >= 2 {
            let poly = MKPolyline(coordinates: draftCoords, count: draftCoords.count)
            poly.title = "draft"
            draftRouteOverlay = poly
            mapView.addOverlay(poly)
        }
        var totalM = 0.0
        for i in 1..<draftCoords.count {
            let a = CLLocation(latitude: draftCoords[i - 1].latitude, longitude: draftCoords[i - 1].longitude)
            let b = CLLocation(latitude: draftCoords[i].latitude, longitude: draftCoords[i].longitude)
            totalM += a.distance(from: b)
        }
        let distText = useMPH ? String(format: "%.2f mi", totalM * 0.000621371) : String(format: "%.2f km", totalM / 1000.0)
        drawStatsLabel.stringValue = "\(draftCoords.count) pts · \(distText)"
    }

    // MARK: - MKMapViewDelegate
    func mapView(_ mapView: MKMapView, rendererFor overlay: MKOverlay) -> MKOverlayRenderer {
        if let poly = overlay as? MKPolyline {
            let r = MKPolylineRenderer(polyline: poly)
            r.strokeColor = poly.title == "draft" ? .systemGreen : .systemBlue
            r.lineWidth = poly.title == "draft" ? 4.0 : 3.5
            return r
        }
        return MKOverlayRenderer(overlay: overlay)
    }

    // MARK: - Gestures & Actions
    @objc private func onMapClick(_ rec: NSClickGestureRecognizer) {
        let pt = rec.location(in: mapView)
        let coord = mapView.convert(pt, toCoordinateFrom: mapView)
        switch activeMode {
        case .teleport:
            pendingTeleport = coord
            if let s = bridge.teleport(lat: coord.latitude, lng: coord.longitude) {
                applyState(s)
            }
        case .twoSpot:
            let start = lastState?.simulation.position.clCoordinate ?? mapView.centerCoordinate
            draftCoords = [start, coord]
            refreshDraftOverlay()
        case .multiSpot, .jump:
            draftCoords.append(coord)
            refreshDraftOverlay()
        case .drawRoute:
            if !drawFreehand {
                draftCoords.append(coord)
                refreshDraftOverlay()
            }
        case .joystick:
            break
        }
    }

    @objc private func onMapDrag(_ rec: NSPanGestureRecognizer) {
        guard activeMode == .drawRoute && drawFreehand else { return }
        let pt = rec.location(in: mapView)
        let coord = mapView.convert(pt, toCoordinateFrom: mapView)
        if rec.state == .began {
            isSketching = true
            draftCoords.append(coord)
            refreshDraftOverlay()
        } else if rec.state == .changed && isSketching {
            if let last = draftCoords.last {
                let d = CLLocation(latitude: last.latitude, longitude: last.longitude).distance(from: CLLocation(latitude: coord.latitude, longitude: coord.longitude))
                if d >= 8.0 {
                    draftCoords.append(coord)
                    refreshDraftOverlay()
                }
            }
        } else {
            isSketching = false
        }
    }

    @objc private func onModeChanged() {
        activeMode = AppMode(rawValue: modeControl.selectedSegment) ?? .teleport
        drawBar.isHidden = activeMode != .drawRoute
        joystickContainer.isHidden = activeMode != .joystick
        mapView.isScrollEnabled = !(activeMode == .drawRoute && drawFreehand)
    }

    @objc private func onLayerChanged() {
        switch layerControl.selectedSegment {
        case 0: mapView.mapType = .standard
        case 1: mapView.mapType = .satellite
        case 2: mapView.mapType = .hybrid
        default: mapView.mapType = .hybridFlyover
        }
    }

    @objc private func onUnitChanged() {
        useMPH = unitControl.selectedSegment == 0
        speedSlider.minValue = useMPH ? 2.2 : 3.6
        speedSlider.maxValue = useMPH ? 74.6 : 120.0
        onSpeedSliderChanged()
        refreshDraftOverlay()
    }

    @objc private func onDrawToolChanged() {
        drawFreehand = drawToolControl.selectedSegment == 0
        mapView.isScrollEnabled = !(activeMode == .drawRoute && drawFreehand)
    }

    @objc private func onDrawUndo() {
        _ = draftCoords.popLast()
        refreshDraftOverlay()
    }

    @objc private func onDrawReverse() {
        draftCoords.reverse()
        refreshDraftOverlay()
    }

    @objc private func onDrawClose() {
        if let first = draftCoords.first, draftCoords.count >= 2 {
            draftCoords.append(first)
            refreshDraftOverlay()
        }
    }

    @objc private func onDrawSmooth() {
        guard draftCoords.count >= 3 else { return }
        var out: [CLLocationCoordinate2D] = [draftCoords[0]]
        for i in 0..<(draftCoords.count - 1) {
            let a = draftCoords[i]
            let b = draftCoords[i + 1]
            out.append(CLLocationCoordinate2D(latitude: a.latitude * 0.75 + b.latitude * 0.25, longitude: a.longitude * 0.75 + b.longitude * 0.25))
            out.append(CLLocationCoordinate2D(latitude: a.latitude * 0.25 + b.latitude * 0.75, longitude: a.longitude * 0.25 + b.longitude * 0.75))
        }
        out.append(draftCoords.last!)
        draftCoords = out
        refreshDraftOverlay()
    }

    @objc private func onClearDraft() {
        draftCoords.removeAll()
        refreshDraftOverlay()
    }

    @objc private func onPrimaryAction() {
        let loopKind = loopPopup.titleOfSelectedItem ?? "once"
        let loopCount = UInt32(max(1, Int(loopCountField.stringValue) ?? 1))
        let profile = profilePopup.titleOfSelectedItem ?? "walking"

        switch activeMode {
        case .teleport:
            let c = pendingTeleport ?? mapView.centerCoordinate
            if let s = bridge.teleport(lat: c.latitude, lng: c.longitude) { applyState(s) }
        case .jump:
            if !draftCoords.isEmpty, let s = bridge.setJumpSpots(draftCoords, autoJump: false) {
                applyState(s)
                if let j = bridge.jump(action: "index", index: 0) { applyState(j) }
            }
        case .twoSpot:
            if draftCoords.count >= 2, let s = bridge.startTwoSpot(start: draftCoords[0], end: draftCoords[1], profile: profile, loopKind: loopKind, loopCount: loopCount) {
                applyState(s)
            }
        case .multiSpot, .drawRoute:
            if draftCoords.count >= 2, let s = bridge.startMultiSpot(draftCoords, loopKind: loopKind, loopCount: loopCount) {
                applyState(s)
            }
        case .joystick:
            cruiseCheck.state = cruiseCheck.state == .on ? .off : .on
            onCruiseToggle()
        }
    }

    @objc private func onSpeedSliderChanged() {
        let val = speedSlider.doubleValue
        speedValueLabel.stringValue = String(format: "%.1f %@", val, useMPH ? "mph" : "km/h")
        let kmh = useMPH ? val / 0.621371 : val
        _ = bridge.setRealism(speedKmh: kmh)
    }

    @objc private func onPresetSpeed(_ sender: NSButton) {
        let kmh = Double(sender.tag) / 10.0
        speedSlider.doubleValue = useMPH ? kmh * 0.621371 : kmh
        onSpeedSliderChanged()
    }

    @objc private func onRealismToggle() {
        _ = bridge.setRealism(
            realistic: realisticCheck.state == .on,
            fluctuation: fluctuationCheck.state == .on,
            cooldown: cooldownCheck.state == .on
        )
    }

    @objc private func onCruiseToggle() {
        _ = bridge.updateJoystick(angleDeg: lastState?.simulation.heading_deg ?? 0, magnitude: cruiseCheck.state == .on ? 1.0 : 0.0, cruiseLock: cruiseCheck.state == .on)
    }

    @objc private func onPauseResume() {
        let act = (lastState?.simulation.paused ?? false) ? "resume" : "pause"
        if let s = bridge.control(act) { applyState(s) }
    }

    @objc private func onStopRoute() {
        if let s = bridge.control("stop") { applyState(s) }
    }

    @objc private func onInstantReset() {
        if let s = bridge.control("reset") { applyState(s, recenter: true) }
    }

    @objc private func onJumpNext() {
        if let s = bridge.jump(action: "next") { applyState(s, recenter: true) }
    }

    @objc private func onJumpPrev() {
        if let s = bridge.jump(action: "prev") { applyState(s, recenter: true) }
    }

    @objc private func onSearchSubmit() {
        let raw = searchField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = raw.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
        if parts.count == 2, let lat = Double(parts[0]), let lng = Double(parts[1]) {
            if let s = bridge.teleport(lat: lat, lng: lng) { applyState(s, recenter: true) }
            return
        }
        if let top = bridge.searchPlaces(raw).first {
            if let s = bridge.teleport(lat: top.coord.lat, lng: top.coord.lng, label: top.name) {
                applyState(s, recenter: true)
            }
        }
    }

    @objc private func onScanDevices() {
        if let s = bridge.scanDevices() { applyState(s) }
    }

    @objc private func onDeviceToggle(_ sender: NSButton) {
        guard let id = sender.identifier?.rawValue else { return }
        if let s = bridge.toggleDevice(id: id, selected: sender.state == .on) { applyState(s) }
    }

    @objc private func onBleRelayToggle() {
        if let s = bridge.setBleRelay(active: bleRelayCheck.state == .on) { applyState(s) }
    }

    @objc private func onFavoriteClicked(_ sender: NSButton) {
        guard let raw = sender.identifier?.rawValue else { return }
        let comps = raw.split(separator: "|")
        let ll = comps[0].split(separator: ",")
        if ll.count == 2, let lat = Double(ll[0]), let lng = Double(ll[1]) {
            let name = comps.count > 1 ? String(comps[1]) : ""
            if let s = bridge.teleport(lat: lat, lng: lng, label: name) { applyState(s, recenter: true) }
        }
    }

    @objc private func onSaveFavorite() {
        let c = lastState?.simulation.position.clCoordinate ?? mapView.centerCoordinate
        if let s = bridge.addFavorite(name: String(format: "Spot %.3f, %.3f", c.latitude, c.longitude), lat: c.latitude, lng: c.longitude) {
            applyState(s)
        }
    }

    @objc func onImportGPX() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.xml]
        panel.canChooseFiles = true
        if panel.runModal() == .OK, let url = panel.url, let xml = try? String(contentsOf: url, encoding: .utf8) {
            if let s = bridge.importGPX(xml) { applyState(s, recenter: true) }
        }
    }

    @objc func onExportGPX() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "meridian_route.gpx"
        if panel.runModal() == .OK, let url = panel.url {
            let xml = bridge.exportGPX()
            try? xml.write(to: url, atomically: true, encoding: .utf8)
        }
    }
}
