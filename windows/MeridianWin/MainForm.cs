namespace MeridianWin;

public sealed class MainForm : Form
{
    private readonly RustBridge _bridge = new();
    private readonly System.Windows.Forms.Timer _timer = new() { Interval = 50 };
    private readonly NativeMapControl _map = new() { Dock = DockStyle.Fill };
    private readonly WinJoystickControl _joystick = new() { Visible = false };

    private FullStateDto? _state;
    private bool _useMph = true;

    private readonly TextBox _searchBox = new() { Width = 210, PlaceholderText = "Search city or lat, lng..." };
    private readonly ComboBox _modeBox = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 120 };
    private readonly ComboBox _layerBox = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 100 };
    private readonly ComboBox _unitBox = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 72 };
    private readonly Label _hudLabel = new() { Dock = DockStyle.Top, Height = 28, BackColor = Color.FromArgb(15, 23, 42), ForeColor = Color.White, TextAlign = ContentAlignment.MiddleLeft, Padding = new Padding(10, 0, 10, 0), Font = new Font("Consolas", 9.5f, FontStyle.Bold) };
    private readonly Label _cooldownLabel = new() { Dock = DockStyle.Top, Height = 26, BackColor = Color.FromArgb(220, 38, 38), ForeColor = Color.White, TextAlign = ContentAlignment.MiddleCenter, Visible = false, Font = new Font("Consolas", 9.5f, FontStyle.Bold) };

    private readonly TrackBar _speedSlider = new() { Minimum = 22, Maximum = 746, Value = 67, TickFrequency = 50, Width = 290 };
    private readonly Label _speedLabel = new() { Text = "6.7 mph", Font = new Font("Consolas", 10f, FontStyle.Bold), AutoSize = true };
    private readonly ComboBox _profileBox = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 140 };
    private readonly ComboBox _loopBox = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 140 };
    private readonly NumericUpDown _loopCount = new() { Minimum = 1, Maximum = 999, Value = 3, Width = 60 };
    private readonly CheckBox _chkRealistic = new() { Text = "Realistic Mode (±30% every 5s)", Checked = true, AutoSize = true };
    private readonly CheckBox _chkFluctuation = new() { Text = "Fluctuation Mode (stationary drift)", Checked = true, AutoSize = true };
    private readonly CheckBox _chkCooldown = new() { Text = "Cooldown Timer Warning", Checked = true, AutoSize = true };
    private readonly CheckBox _chkCruise = new() { Text = "Joystick Cruise Lock", AutoSize = true };
    private readonly CheckBox _chkBleRelay = new() { Text = "Android → Multi-iPhone BLE Relay", Checked = true, AutoSize = true };
    private readonly CheckedListBox _deviceList = new() { Width = 300, Height = 220 };
    private readonly ListBox _favList = new() { Width = 300, Height = 220 };
    private readonly Panel _drawBar = new() { Dock = DockStyle.Bottom, Height = 38, BackColor = Color.FromArgb(241, 245, 249), Visible = false, Padding = new Padding(8, 5, 8, 5) };
    private readonly Label _drawStats = new() { Text = "0 pts", AutoSize = true, Font = new Font("Consolas", 9.5f, FontStyle.Bold) };

    public MainForm()
    {
        Text = "Meridian GPS Spoofer by Cashout PT. 5";
        Size = new Size(1340, 820);
        StartPosition = FormStartPosition.CenterScreen;
        BuildUi();
        LoadInitial();
        _timer.Tick += (_, _) =>
        {
            _bridge.Tick(0.05);
            if (_bridge.GetTelemetry() is { } t) ApplyTelemetry(t);
        };
        _timer.Start();
    }

    private void BuildUi()
    {
        // Top Toolbar
        var top = new FlowLayoutPanel { Dock = DockStyle.Top, Height = 44, Padding = new Padding(8, 7, 8, 4), BackColor = Color.White, WrapContents = false };
        var goBtn = new Button { Text = "Go", Width = 44 };
        goBtn.Click += (_, _) => OnSearch();

        _modeBox.Items.AddRange(new object[] { "Teleport", "Jump", "Two-Spot", "Multi-Spot", "Draw Route", "360° Joystick" });
        _modeBox.SelectedIndex = 0;
        _modeBox.SelectedIndexChanged += (_, _) => OnModeChanged();

        _layerBox.Items.AddRange(new object[] { "Hybrid", "Satellite", "Standard", "Terrain", "Tactical" });
        _layerBox.SelectedIndex = 0;
        _layerBox.SelectedIndexChanged += (_, _) => { _map.MapLayer = (_layerBox.SelectedItem?.ToString() ?? "hybrid").ToLowerInvariant() == "tactical" ? "dark" : (_layerBox.SelectedItem?.ToString() ?? "hybrid").ToLowerInvariant(); _map.Invalidate(); };

        _unitBox.Items.AddRange(new object[] { "MPH", "KM/H" });
        _unitBox.SelectedIndex = 0;
        _unitBox.SelectedIndexChanged += (_, _) => OnUnitChanged();

        var startBtn = new Button { Text = "Start / Execute", BackColor = Color.FromArgb(2, 132, 199), ForeColor = Color.White, FlatStyle = FlatStyle.Flat, Width = 115 };
        startBtn.Click += (_, _) => OnPrimaryAction();

        var resetBtn = new Button { Text = "Instant Reset", BackColor = Color.FromArgb(220, 38, 38), ForeColor = Color.White, FlatStyle = FlatStyle.Flat, Width = 105 };
        resetBtn.Click += (_, _) => { if (_bridge.Control("reset") is { } s) ApplyFull(s, true); };

        top.Controls.AddRange(new Control[] { _searchBox, goBtn, _modeBox, _layerBox, _unitBox, startBtn, resetBtn });

        // Draw Toolbar
        var drawFlow = new FlowLayoutPanel { Dock = DockStyle.Fill, WrapContents = false };
        var btnFree = new Button { Text = "Freehand", Width = 80 };
        var btnLine = new Button { Text = "Line Tool", Width = 80 };
        var btnUndo = new Button { Text = "Undo", Width = 60 };
        var btnSmooth = new Button { Text = "Smooth", Width = 68 };
        var btnClose = new Button { Text = "Close Loop", Width = 84 };
        var btnClear = new Button { Text = "Clear", Width = 60 };
        btnFree.Click += (_, _) => _map.DrawFreehand = true;
        btnLine.Click += (_, _) => _map.DrawFreehand = false;
        btnUndo.Click += (_, _) => { if (_map.DraftPoints.Count > 0) _map.DraftPoints.RemoveAt(_map.DraftPoints.Count - 1); UpdateDrawStats(); _map.Invalidate(); };
        btnSmooth.Click += (_, _) => SmoothDraft();
        btnClose.Click += (_, _) => { if (_map.DraftPoints.Count >= 2) { _map.DraftPoints.Add(_map.DraftPoints[0]); UpdateDrawStats(); _map.Invalidate(); } };
        btnClear.Click += (_, _) => { _map.DraftPoints.Clear(); UpdateDrawStats(); _map.Invalidate(); };
        drawFlow.Controls.AddRange(new Control[] { btnFree, btnLine, btnUndo, btnSmooth, btnClose, btnClear, _drawStats });
        _drawBar.Controls.Add(drawFlow);

        // Right Tabbed Sidebar
        var tabs = new TabControl { Dock = DockStyle.Right, Width = 350 };
        var tCtrl = new TabPage("Controls");
        var ctrlFlow = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown, Padding = new Padding(10), AutoScroll = true, WrapContents = false };

        _speedSlider.Scroll += (_, _) => OnSpeedChanged();
        _profileBox.Items.AddRange(new object[] { "walking", "cycling", "driving" });
        _profileBox.SelectedIndex = 0;
        _loopBox.Items.AddRange(new object[] { "once", "repeat", "round_trip", "circle", "infinite" });
        _loopBox.SelectedIndex = 0;

        _chkRealistic.CheckedChanged += (_, _) => SyncRealism();
        _chkFluctuation.CheckedChanged += (_, _) => SyncRealism();
        _chkCooldown.CheckedChanged += (_, _) => SyncRealism();
        _chkCruise.CheckedChanged += (_, _) => _bridge.UpdateJoystick(_state?.Simulation.HeadingDeg ?? 0, _chkCruise.Checked ? 1.0 : 0.0, _chkCruise.Checked);

        var playPanel = new FlowLayoutPanel { Width = 310, Height = 36 };
        var btnPause = new Button { Text = "Pause/Resume", Width = 100 };
        var btnStop = new Button { Text = "Stop", Width = 64 };
        var btnNext = new Button { Text = "Next Jump", Width = 84 };
        btnPause.Click += (_, _) => { if (_bridge.Control(_state?.Simulation.Paused == true ? "resume" : "pause") is { } s) ApplyFull(s); };
        btnStop.Click += (_, _) => { if (_bridge.Control("stop") is { } s) ApplyFull(s); };
        btnNext.Click += (_, _) => { if (_bridge.Jump("next") is { } s) ApplyFull(s, true); };
        playPanel.Controls.AddRange(new Control[] { btnPause, btnStop, btnNext });

        ctrlFlow.Controls.AddRange(new Control[] {
            new Label { Text = "Dynamic Speed", Font = new Font("Segoe UI", 9.5f, FontStyle.Bold), AutoSize = true },
            _speedLabel, _speedSlider,
            new Label { Text = "Travel Profile & Loop Mode", Font = new Font("Segoe UI", 9.5f, FontStyle.Bold), AutoSize = true },
            _profileBox, _loopBox, _loopCount, playPanel,
            _chkRealistic, _chkFluctuation, _chkCooldown, _chkCruise
        });
        tCtrl.Controls.Add(ctrlFlow);

        var tDev = new TabPage("Devices (10)");
        var devFlow = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown, Padding = new Padding(10), WrapContents = false };
        var btnScan = new Button { Text = "Scan USB / Wi-Fi Devices", Width = 200 };
        btnScan.Click += (_, _) => { if (_bridge.ScanDevices() is { } s) ApplyFull(s); };
        _chkBleRelay.CheckedChanged += (_, _) => _bridge.SetBleRelay(_chkBleRelay.Checked);
        _deviceList.ItemCheck += (_, e) =>
        {
            if (_state != null && e.Index < _state.Fleet.Devices.Count)
                _bridge.ToggleDevice(_state.Fleet.Devices[e.Index].Id, e.NewValue == CheckState.Checked);
        };
        devFlow.Controls.AddRange(new Control[] { btnScan, _chkBleRelay, _deviceList });
        tDev.Controls.Add(devFlow);

        var tGpx = new TabPage("Routes & GPX");
        var gpxFlow = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown, Padding = new Padding(10), WrapContents = false };
        var btnImp = new Button { Text = "Import .GPX", Width = 120 };
        var btnExp = new Button { Text = "Export .GPX", Width = 120 };
        var btnFav = new Button { Text = "★ Save Current Spot", Width = 150 };
        btnImp.Click += (_, _) => ImportGpx();
        btnExp.Click += (_, _) => ExportGpx();
        btnFav.Click += (_, _) => { var p = _state?.Simulation.Position ?? _map.GpsPos; if (_bridge.AddFavorite($"Spot {p.Lat:F3}, {p.Lng:F3}", p.Lat, p.Lng) is { } s) ApplyFull(s); };
        _favList.DoubleClick += (_, _) =>
        {
            if (_state?.Store != null && _favList.SelectedIndex >= 0 && _favList.SelectedIndex < _state.Store.Favorites.Count)
            {
                var f = _state.Store.Favorites[_favList.SelectedIndex];
                if (_bridge.Teleport(f.Coord.Lat, f.Coord.Lng, f.Name) is { } s) ApplyFull(s, true);
            }
        };
        gpxFlow.Controls.AddRange(new Control[] { btnImp, btnExp, btnFav, new Label { Text = "Favorites (double-click to teleport)", AutoSize = true }, _favList });
        tGpx.Controls.Add(gpxFlow);

        tabs.TabPages.AddRange(new[] { tCtrl, tDev, tGpx });

        // Map container + floating joystick
        var mapPanel = new Panel { Dock = DockStyle.Fill };
        _joystick.Anchor = AnchorStyles.Bottom | AnchorStyles.Right;
        _joystick.Location = new Point(mapPanel.Width - 170, mapPanel.Height - 170);
        _joystick.OnChanged += (angle, mag) => _bridge.UpdateJoystick(angle, mag);
        _map.OnMapClicked += OnMapClick;
        _map.OnDraftChanged += UpdateDrawStats;
        mapPanel.Controls.Add(_joystick);
        mapPanel.Controls.Add(_map);
        mapPanel.Controls.Add(_drawBar);
        mapPanel.Controls.Add(_cooldownLabel);
        mapPanel.Controls.Add(_hudLabel);

        Controls.Add(mapPanel);
        Controls.Add(tabs);
        Controls.Add(top);
    }

    private void LoadInitial()
    {
        if (_bridge.GetState() is { } s) ApplyFull(s, true);
    }

    private void ApplyFull(FullStateDto s, bool recenter = false)
    {
        _state = s;
        ApplyTelemetry(s);
        _deviceList.Items.Clear();
        foreach (var d in s.Fleet.Devices)
            _deviceList.Items.Add($"{d.Name} [{d.Transport.ToUpperInvariant()}] · {d.BatteryPct}%", d.Selected);
        if (s.Store != null)
        {
            _favList.Items.Clear();
            foreach (var f in s.Store.Favorites) _favList.Items.Add($"★ {f.Name}");
        }
        if (recenter)
        {
            _map.CenterLat = s.Simulation.Position.Lat;
            _map.CenterLng = s.Simulation.Position.Lng;
            _map.Invalidate();
        }
    }

    private void ApplyTelemetry(FullStateDto s)
    {
        _state = s;
        var sim = s.Simulation;
        _map.GpsPos = sim.Position;
        _map.HeadingDeg = sim.HeadingDeg;
        _map.SpoofingActive = sim.SpoofingActive;
        _map.ActivePath = sim.EffectivePath;
        _map.Invalidate();

        double spd = _useMph ? sim.EffectiveSpeedKmh * 0.621371 : sim.EffectiveSpeedKmh;
        string unit = _useMph ? "mph" : "km/h";
        string status = sim.SpoofingActive ? (sim.Running ? "SIMULATING" : "SPOOFING ACTIVE") : "REAL GPS (RESET)";
        _hudLabel.Text = $"{status}  |  {sim.Position.Lat:F5}, {sim.Position.Lng:F5}  |  {spd:F1} {unit}  |  HDG {sim.HeadingDeg:F0}°  |  Fleet {s.Fleet.ActiveCount}/{s.Fleet.MaxDevices}";

        if (sim.Cooldown.Enabled && sim.Cooldown.RemainingS > 0)
        {
            _cooldownLabel.Visible = true;
            _cooldownLabel.Text = $"COOLDOWN TIMER {sim.Cooldown.RemainingS / 60:D2}:{sim.Cooldown.RemainingS % 60:D2} — Wait before game actions";
        }
        else _cooldownLabel.Visible = false;
    }

    private void OnModeChanged()
    {
        _map.ActiveMode = _modeBox.SelectedIndex switch
        {
            1 => "jump_teleport",
            2 => "two_spot",
            3 => "multi_spot",
            4 => "draw_route",
            5 => "joystick",
            _ => "teleport",
        };
        _drawBar.Visible = _map.ActiveMode == "draw_route";
        _joystick.Visible = _map.ActiveMode == "joystick";
    }

    private void OnUnitChanged()
    {
        _useMph = _unitBox.SelectedIndex == 0;
        _map.UseMph = _useMph;
        _speedSlider.Minimum = _useMph ? 22 : 36;
        _speedSlider.Maximum = _useMph ? 746 : 1200;
        OnSpeedChanged();
    }

    private void OnSpeedChanged()
    {
        double val = _speedSlider.Value / 10.0;
        _speedLabel.Text = $"{val:F1} {(_useMph ? "mph" : "km/h")}";
        _bridge.SetRealism(speedKmh: _useMph ? val / 0.621371 : val);
    }

    private void SyncRealism() => _bridge.SetRealism(realistic: _chkRealistic.Checked, fluctuation: _chkFluctuation.Checked, cooldown: _chkCooldown.Checked);

    private void OnMapClick(CoordDto c)
    {
        if (_map.ActiveMode == "teleport")
        {
            if (_bridge.Teleport(c.Lat, c.Lng) is { } s) ApplyFull(s);
        }
        else if (_map.ActiveMode == "two_spot")
        {
            _map.DraftPoints.Clear();
            _map.DraftPoints.Add(_state?.Simulation.Position ?? _map.GpsPos);
            _map.DraftPoints.Add(c);
            _map.Invalidate();
        }
        else if (_map.ActiveMode is "multi_spot" or "jump_teleport" || (_map.ActiveMode == "draw_route" && !_map.DrawFreehand))
        {
            _map.DraftPoints.Add(c);
            UpdateDrawStats();
            _map.Invalidate();
        }
    }

    private void OnPrimaryAction()
    {
        string prof = _profileBox.SelectedItem?.ToString() ?? "walking";
        string loop = _loopBox.SelectedItem?.ToString() ?? "once";
        uint count = (uint)_loopCount.Value;

        if (_map.ActiveMode == "jump_teleport" && _map.DraftPoints.Count > 0)
        {
            _bridge.SetJumpSpots(_map.DraftPoints, false);
            if (_bridge.Jump("index", 0) is { } s) ApplyFull(s, true);
        }
        else if (_map.ActiveMode == "two_spot" && _map.DraftPoints.Count >= 2)
        {
            if (_bridge.StartTwoSpot(_map.DraftPoints[0], _map.DraftPoints[1], prof, loop, count) is { } s) ApplyFull(s);
        }
        else if (_map.ActiveMode is "multi_spot" or "draw_route" && _map.DraftPoints.Count >= 2)
        {
            if (_bridge.StartMultiSpot(_map.DraftPoints, loop, count) is { } s) ApplyFull(s);
        }
    }

    private void OnSearch()
    {
        var raw = _searchBox.Text.Trim();
        var parts = raw.Split(',');
        if (parts.Length == 2 && double.TryParse(parts[0], out double lat) && double.TryParse(parts[1], out double lng))
        {
            if (_bridge.Teleport(lat, lng) is { } s) ApplyFull(s, true);
            return;
        }
        var top = _bridge.SearchPlaces(raw).FirstOrDefault();
        if (top != null && _bridge.Teleport(top.Coord.Lat, top.Coord.Lng, top.Name) is { } st) ApplyFull(st, true);
    }

    private void UpdateDrawStats() => _drawStats.Text = $"{_map.DraftPoints.Count} pts";

    private void SmoothDraft()
    {
        if (_map.DraftPoints.Count < 3) return;
        var pts = _map.DraftPoints.ToList();
        _map.DraftPoints.Clear();
        _map.DraftPoints.Add(pts[0]);
        for (int i = 0; i < pts.Count - 1; i++)
        {
            _map.DraftPoints.Add(new CoordDto(pts[i].Lat * 0.75 + pts[i + 1].Lat * 0.25, pts[i].Lng * 0.75 + pts[i + 1].Lng * 0.25));
            _map.DraftPoints.Add(new CoordDto(pts[i].Lat * 0.25 + pts[i + 1].Lat * 0.75, pts[i].Lng * 0.25 + pts[i + 1].Lng * 0.75));
        }
        _map.DraftPoints.Add(pts[^1]);
        UpdateDrawStats();
        _map.Invalidate();
    }

    private void ImportGpx()
    {
        using var dlg = new OpenFileDialog { Filter = "GPX Files (*.gpx)|*.gpx|All Files (*.*)|*.*" };
        if (dlg.ShowDialog() == DialogResult.OK && _bridge.ImportGpx(File.ReadAllText(dlg.FileName)) is { } s) ApplyFull(s, true);
    }

    private void ExportGpx()
    {
        using var dlg = new SaveFileDialog { Filter = "GPX Files (*.gpx)|*.gpx", FileName = "meridian_route.gpx" };
        if (dlg.ShowDialog() == DialogResult.OK) File.WriteAllText(dlg.FileName, _bridge.ExportGpx());
    }

    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        _timer.Stop();
        _bridge.Dispose();
        base.OnFormClosed(e);
    }
}

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new MainForm());
    }
}
