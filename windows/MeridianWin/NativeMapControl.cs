using System.Collections.Concurrent;
using System.Drawing.Drawing2D;

namespace MeridianWin;

/// <summary>100% native GDI+ multi-layer map control with Satellite, Hybrid, Standard, Terrain, and Tactical views plus Freehand/Line route drawing.</summary>
public sealed class NativeMapControl : Control
{
    public double CenterLat { get; set; } = 37.8087;
    public double CenterLng { get; set; } = -122.4098;
    public double Zoom { get; set; } = 15.0;
    public string MapLayer { get; set; } = "hybrid";
    public string ActiveMode { get; set; } = "teleport";
    public bool DrawFreehand { get; set; } = true;
    public bool UseMph { get; set; } = true;

    public CoordDto GpsPos { get; set; } = new(37.8087, -122.4098);
    public double HeadingDeg { get; set; }
    public bool SpoofingActive { get; set; } = true;
    public List<CoordDto> ActivePath { get; set; } = new();
    public List<CoordDto> DraftPoints { get; } = new();

    public event Action<CoordDto>? OnMapClicked;
    public event Action? OnDraftChanged;

    private readonly HttpClient _http = new();
    private readonly ConcurrentDictionary<string, Bitmap?> _tiles = new();
    private bool _dragging;
    private bool _sketching;
    private Point _dragStart;
    private double _dragOriginLat;
    private double _dragOriginLng;
    private bool _dragMoved;

    public NativeMapControl()
    {
        DoubleBuffered = true;
        BackColor = Color.FromArgb(20, 32, 46);
        Cursor = Cursors.Cross;
        _http.DefaultRequestHeaders.UserAgent.ParseAdd("MeridianGPSSpoofer/1.0");
    }

    private static (double x, double y) LatLngToWorld(double lat, double lng, double zoom)
    {
        double scale = 256.0 * Math.Pow(2.0, zoom);
        double x = ((lng + 180.0) / 360.0) * scale;
        double sinLat = Math.Sin(lat * Math.PI / 180.0);
        double y = (0.5 - Math.Log((1.0 + sinLat) / (1.0 - sinLat)) / (4.0 * Math.PI)) * scale;
        return (x, y);
    }

    private static CoordDto WorldToLatLng(double x, double y, double zoom)
    {
        double scale = 256.0 * Math.Pow(2.0, zoom);
        double lng = (x / scale) * 360.0 - 180.0;
        double n = Math.PI - (2.0 * Math.PI * y) / scale;
        double lat = (180.0 / Math.PI) * Math.Atan(0.5 * (Math.Exp(n) - Math.Exp(-n)));
        return new CoordDto(Math.Clamp(lat, -85.0, 85.0), ((lng + 540.0) % 360.0) - 180.0);
    }

    private PointF LatLngToScreen(double lat, double lng)
    {
        var c = LatLngToWorld(CenterLat, CenterLng, Zoom);
        var p = LatLngToWorld(lat, lng, Zoom);
        return new PointF((float)(Width / 2.0 + (p.x - c.x)), (float)(Height / 2.0 + (p.y - c.y)));
    }

    private CoordDto ScreenToLatLng(float sx, float sy)
    {
        var c = LatLngToWorld(CenterLat, CenterLng, Zoom);
        return WorldToLatLng(c.x + (sx - Width / 2.0), c.y + (sy - Height / 2.0), Zoom);
    }

    private string TileUrl(string layer, int z, int x, int y) => layer switch
    {
        "satellite" or "hybrid" => $"https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
        "terrain" => $"https://a.tile.opentopomap.org/{z}/{x}/{y}.png",
        "dark" => $"https://a.basemaps.cartocdn.com/dark_all/{z}/{x}/{y}.png",
        _ => $"https://tile.openstreetmap.org/{z}/{x}/{y}.png",
    };

    private Bitmap? GetTile(string layer, int z, int x, int y)
    {
        int max = 1 << z;
        if (y < 0 || y >= max) return null;
        int wx = ((x % max) + max) % max;
        string key = $"{layer}/{z}/{wx}/{y}";
        if (_tiles.TryGetValue(key, out var bmp)) return bmp;
        if (_tiles.Count > 180) _tiles.Clear();
        _tiles[key] = null;
        _ = Task.Run(async () =>
        {
            try
            {
                var bytes = await _http.GetByteArrayAsync(TileUrl(layer, z, wx, y));
                using var ms = new MemoryStream(bytes);
                _tiles[key] = new Bitmap(ms);
                if (!IsDisposed) BeginInvoke(Invalidate);
            }
            catch { }
        });
        return null;
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;

        // Crisp dark/light fallback grid underneath tiles
        bool darkBg = MapLayer is "satellite" or "hybrid" or "dark";
        g.Clear(darkBg ? Color.FromArgb(18, 28, 38) : Color.FromArgb(236, 242, 248));
        using (var gridPen = new Pen(darkBg ? Color.FromArgb(34, 48, 64) : Color.FromArgb(215, 224, 234), 1))
        {
            for (int gx = 0; gx < Width; gx += 48) g.DrawLine(gridPen, gx, 0, gx, Height);
            for (int gy = 0; gy < Height; gy += 48) g.DrawLine(gridPen, 0, gy, Width, gy);
        }

        // Draw high-resolution slippy map tiles
        int z = Math.Clamp((int)Math.Round(Zoom), 2, 18);
        double scale = Math.Pow(2.0, Zoom - z);
        double tileSize = 256.0 * scale;
        var cw = LatLngToWorld(CenterLat, CenterLng, z);
        double originX = cw.x * scale - Width / 2.0;
        double originY = cw.y * scale - Height / 2.0;

        int sx = (int)Math.Floor(originX / tileSize);
        int ex = (int)Math.Ceiling((originX + Width) / tileSize);
        int sy = (int)Math.Floor(originY / tileSize);
        int ey = (int)Math.Ceiling((originY + Height) / tileSize);

        for (int tx = sx; tx <= ex; tx++)
        {
            for (int ty = sy; ty <= ey; ty++)
            {
                var bmp = GetTile(MapLayer, z, tx, ty);
                if (bmp != null)
                {
                    float dx = (float)(tx * tileSize - originX);
                    float dy = (float)(ty * tileSize - originY);
                    g.DrawImage(bmp, dx, dy, (float)tileSize + 1f, (float)tileSize + 1f);
                }
            }
        }

        // Active simulation path
        if (ActivePath.Count >= 2)
        {
            var pts = ActivePath.Select(p => LatLngToScreen(p.Lat, p.Lng)).ToArray();
            using var glow = new Pen(Color.FromArgb(110, 56, 189, 248), 8f) { LineJoin = LineJoin.Round };
            using var core = new Pen(Color.FromArgb(255, 14, 165, 233), 3.5f) { LineJoin = LineJoin.Round };
            g.DrawLines(glow, pts);
            g.DrawLines(core, pts);
        }

        // Draft / Drawn custom route
        if (DraftPoints.Count >= 2)
        {
            var pts = DraftPoints.Select(p => LatLngToScreen(p.Lat, p.Lng)).ToArray();
            using var pen = new Pen(Color.FromArgb(255, 16, 185, 129), 4f) { LineJoin = LineJoin.Round };
            g.DrawLines(pen, pts);
        }
        for (int i = 0; i < DraftPoints.Count; i++)
        {
            if (ActiveMode == "draw_route" && DrawFreehand && i != 0 && i != DraftPoints.Count - 1) continue;
            var sp = LatLngToScreen(DraftPoints[i].Lat, DraftPoints[i].Lng);
            using var br = new SolidBrush(i == 0 ? Color.FromArgb(5, 150, 105) : Color.FromArgb(2, 132, 199));
            g.FillEllipse(br, sp.X - 8, sp.Y - 8, 16, 16);
            g.DrawEllipse(Pens.White, sp.X - 8, sp.Y - 8, 16, 16);
        }

        // Live GPS Position Marker
        var pos = LatLngToScreen(GpsPos.Lat, GpsPos.Lng);
        using (var halo = new SolidBrush(Color.FromArgb(60, 14, 165, 233)))
            g.FillEllipse(halo, pos.X - 24, pos.Y - 24, 48, 48);
        using (var dot = new SolidBrush(SpoofingActive ? Color.FromArgb(2, 132, 199) : Color.Gray))
            g.FillEllipse(dot, pos.X - 9, pos.Y - 9, 18, 18);
        using (var ring = new Pen(Color.White, 2.5f))
            g.DrawEllipse(ring, pos.X - 9, pos.Y - 9, 18, 18);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if (ActiveMode == "draw_route" && DrawFreehand && e.Button == MouseButtons.Left)
        {
            _sketching = true;
            DraftPoints.Add(ScreenToLatLng(e.X, e.Y));
            OnDraftChanged?.Invoke();
            Invalidate();
            return;
        }
        _dragging = true;
        _dragMoved = false;
        _dragStart = e.Location;
        _dragOriginLat = CenterLat;
        _dragOriginLng = CenterLng;
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (_sketching)
        {
            var last = DraftPoints[^1];
            var lsp = LatLngToScreen(last.Lat, last.Lng);
            double sdx = e.X - lsp.X, sdy = e.Y - lsp.Y;
            if (Math.Sqrt(sdx * sdx + sdy * sdy) >= 12)
            {
                DraftPoints.Add(ScreenToLatLng(e.X, e.Y));
                OnDraftChanged?.Invoke();
                Invalidate();
            }
            return;
        }
        if (!_dragging) return;
        int dx = e.X - _dragStart.X;
        int dy = e.Y - _dragStart.Y;
        if (Math.Sqrt(dx * dx + dy * dy) > 4)
        {
            _dragMoved = true;
            var o = LatLngToWorld(_dragOriginLat, _dragOriginLng, Zoom);
            var next = WorldToLatLng(o.x - dx, o.y - dy, Zoom);
            CenterLat = next.Lat;
            CenterLng = next.Lng;
            Invalidate();
        }
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        if (_sketching)
        {
            _sketching = false;
            return;
        }
        if (!_dragging) return;
        _dragging = false;
        if (!_dragMoved)
        {
            OnMapClicked?.Invoke(ScreenToLatLng(e.X, e.Y));
        }
    }

    protected override void OnMouseWheel(MouseEventArgs e)
    {
        Zoom = Math.Clamp(Zoom + (e.Delta > 0 ? 0.6 : -0.6), 2.0, 18.0);
        Invalidate();
    }
}

/// <summary>Native 360-degree directional joystick control for Windows.</summary>
public sealed class WinJoystickControl : Control
{
    public event Action<double, double>? OnChanged;
    private PointF _knob;
    private bool _dragging;

    public WinJoystickControl()
    {
        DoubleBuffered = true;
        Size = new Size(148, 148);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        float cx = Width / 2f, cy = Height / 2f, r = Math.Min(Width, Height) * 0.44f;
        using var bg = new SolidBrush(Color.FromArgb(18, 28, 46));
        g.FillEllipse(bg, cx - r, cy - r, r * 2, r * 2);
        using var border = new Pen(Color.FromArgb(71, 85, 105), 2f);
        g.DrawEllipse(border, cx - r, cy - r, r * 2, r * 2);
        using var font = new Font("Segoe UI", 8f, FontStyle.Bold);
        g.DrawString("N", font, Brushes.LightGray, cx - 5, cy - r + 4);
        g.DrawString("S", font, Brushes.LightGray, cx - 5, cy + r - 16);
        g.DrawString("W", font, Brushes.LightGray, cx - r + 5, cy - 7);
        g.DrawString("E", font, Brushes.LightGray, cx + r - 14, cy - 7);

        float kx = cx + _knob.X, ky = cy + _knob.Y;
        using var kb = new SolidBrush(Color.FromArgb(2, 132, 199));
        g.FillEllipse(kb, kx - 18, ky - 18, 36, 36);
        using var kp = new Pen(Color.White, 2.5f);
        g.DrawEllipse(kp, kx - 18, ky - 18, 36, 36);
    }

    protected override void OnMouseDown(MouseEventArgs e) { _dragging = true; UpdateKnob(e.Location); }
    protected override void OnMouseMove(MouseEventArgs e) { if (_dragging) UpdateKnob(e.Location); }
    protected override void OnMouseUp(MouseEventArgs e) { _dragging = false; _knob = PointF.Empty; Invalidate(); OnChanged?.Invoke(0, 0); }

    private void UpdateKnob(Point pt)
    {
        float cx = Width / 2f, cy = Height / 2f, maxR = Math.Min(Width, Height) * 0.44f - 18f;
        float dx = pt.X - cx, dy = pt.Y - cy;
        float dist = MathF.Sqrt(dx * dx + dy * dy);
        if (dist > maxR && dist > 0) { dx = dx / dist * maxR; dy = dy / dist * maxR; }
        _knob = new PointF(dx, dy);
        Invalidate();
        double angle = (Math.Atan2(dx, -dy) * 180.0 / Math.PI + 360.0) % 360.0;
        OnChanged?.Invoke(angle, Math.Min(1.0, dist / maxR));
    }
}
