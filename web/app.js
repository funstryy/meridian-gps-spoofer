(() => {
  'use strict';

  const KMH_TO_MPH = 0.621371192;
  const M_TO_MI = 0.000621371192;
  const M_TO_FT = 3.2808399;

  const TILE_URLS = {
    standard: (z, x, y) => `https://tile.openstreetmap.org/${z}/${x}/${y}.png`,
    satellite: (z, x, y) => `https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/${z}/${y}/${x}`,
    hybrid: (z, x, y) => `https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/${z}/${y}/${x}`,
    terrain: (z, x, y) => `https://a.tile.opentopomap.org/${z}/${x}/${y}.png`,
    dark: (z, x, y) => `https://a.basemaps.cartocdn.com/dark_all/${z}/${x}/${y}.png`,
  };

  const state = {
    sim: null,
    fleet: null,
    store: null,
    activeMode: 'teleport',
    mapLayer: 'standard',
    unit: 'mph', // default to MPH
    // Map camera (Web Mercator)
    centerLat: 37.8087,
    centerLng: -122.4098,
    zoom: 15.0,
    followPos: true,
    // Draft points placed on map before starting
    pendingTeleport: null,
    draftPoints: [],
    // Custom Route Drawing state
    drawTool: 'freehand', // 'freehand' | 'line'
    isSketching: false,
    cursorLatLng: null,
    // Map drag state
    dragging: false,
    dragStartX: 0,
    dragStartY: 0,
    dragOriginLat: 0,
    dragOriginLng: 0,
    dragMoved: false,
    // Joystick state
    joyActive: false,
    joyAngle: 0,
    joyMag: 0,
    keysDown: new Set(),
    lastJoySend: 0,
    // Mirror selected device
    mirrorDeviceId: null,
    // Tile cache
    tileCache: new Map(),
    // Live speed sparkline history (km/h)
    speedHistory: new Array(60).fill(0),
    lastSparkTick: 0,
  };

  const $ = (id) => document.getElementById(id);
  const canvas = $('map-canvas');
  const ctx = canvas.getContext('2d');
  const mirrorCanvas = $('mirror-canvas');
  const mctx = mirrorCanvas.getContext('2d');
  const sparkCanvas = $('speed-sparkline');
  const sctx = sparkCanvas.getContext('2d');

  // --- Unit Conversion & Formatting ---
  function kmhToDisplay(kmh) {
    return state.unit === 'mph' ? kmh * KMH_TO_MPH : kmh;
  }

  function displayToKmh(val) {
    return state.unit === 'mph' ? val / KMH_TO_MPH : val;
  }

  function formatDist(meters) {
    if (state.unit === 'mph') {
      const mi = meters * M_TO_MI;
      return mi >= 0.1 ? `${mi.toFixed(2)} mi` : `${Math.round(meters * M_TO_FT)} ft`;
    }
    return meters >= 1000 ? `${(meters / 1000).toFixed(2)} km` : `${Math.round(meters)} m`;
  }

  function formatKm(km) {
    return state.unit === 'mph' ? `${(km * KMH_TO_MPH).toFixed(2)} mi` : `${km.toFixed(2)} km`;
  }

  function cardinalFromDeg(deg) {
    const dirs = ['N', 'NE', 'E', 'SE', 'S', 'SW', 'W', 'NW'];
    return dirs[Math.round(((deg % 360) + 360) % 360 / 45) % 8];
  }

  function haversineM(a, b) {
    const R = 6371008.8;
    const dLat = ((b.lat - a.lat) * Math.PI) / 180;
    const dLng = ((b.lng - a.lng) * Math.PI) / 180;
    const la1 = (a.lat * Math.PI) / 180;
    const la2 = (b.lat * Math.PI) / 180;
    const h = Math.sin(dLat / 2) ** 2 + Math.cos(la1) * Math.cos(la2) * Math.sin(dLng / 2) ** 2;
    return 2 * R * Math.asin(Math.min(1, Math.sqrt(h)));
  }

  function polylineLengthM(pts) {
    let total = 0;
    for (let i = 1; i < pts.length; i++) total += haversineM(pts[i - 1], pts[i]);
    return total;
  }

  // --- Web Mercator Projection Helpers ---
  function latLngToWorld(lat, lng, zoom) {
    const scale = 256 * Math.pow(2, zoom);
    const x = ((lng + 180) / 360) * scale;
    const sinLat = Math.sin((lat * Math.PI) / 180);
    const y = (0.5 - Math.log((1 + sinLat) / (1 - sinLat)) / (4 * Math.PI)) * scale;
    return { x, y };
  }

  function worldToLatLng(x, y, zoom) {
    const scale = 256 * Math.pow(2, zoom);
    const lng = (x / scale) * 360 - 180;
    const n = Math.PI - (2 * Math.PI * y) / scale;
    const lat = (180 / Math.PI) * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n)));
    return { lat: Math.max(-85, Math.min(85, lat)), lng: ((lng + 540) % 360) - 180 };
  }

  function latLngToScreen(lat, lng) {
    const c = latLngToWorld(state.centerLat, state.centerLng, state.zoom);
    const p = latLngToWorld(lat, lng, state.zoom);
    return {
      x: canvas.clientWidth / 2 + (p.x - c.x),
      y: canvas.clientHeight / 2 + (p.y - c.y),
    };
  }

  function screenToLatLng(sx, sy) {
    const c = latLngToWorld(state.centerLat, state.centerLng, state.zoom);
    const wx = c.x + (sx - canvas.clientWidth / 2);
    const wy = c.y + (sy - canvas.clientHeight / 2);
    return worldToLatLng(wx, wy, state.zoom);
  }

  // --- API Helpers ---
  async function api(path, method = 'GET', body = null) {
    const opts = { method, headers: {} };
    if (body !== null) {
      opts.headers['Content-Type'] = 'application/json';
      opts.body = typeof body === 'string' ? body : JSON.stringify(body);
    }
    const res = await fetch(path, opts);
    if (!res.ok) {
      const err = await res.json().catch(() => ({ error: res.statusText }));
      throw new Error(err.error || 'Request failed');
    }
    const ct = res.headers.get('content-type') || '';
    if (ct.includes('application/json')) return res.json();
    return res.text();
  }

  let toastTimer = null;
  function showToast(msg) {
    const el = $('toast');
    el.textContent = msg;
    el.classList.remove('hidden');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add('hidden'), 2800);
  }

  function formatCoord(lat, lng) {
    const ns = lat >= 0 ? 'N' : 'S';
    const ew = lng >= 0 ? 'E' : 'W';
    return [`${Math.abs(lat).toFixed(6)}° ${ns}`, `${Math.abs(lng).toFixed(6)}° ${ew}`];
  }

  function formatClock(totalSec) {
    const s = Math.max(0, Math.floor(totalSec));
    const hrs = Math.floor(s / 3600);
    const mins = Math.floor((s % 3600) / 60);
    const secs = s % 60;
    if (hrs > 0) return `${hrs}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
    return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }

  // --- Unit Switcher (MPH / KM/H) ---
  function setUnit(unit) {
    state.unit = unit;
    $('btn-unit-mph').classList.toggle('active', unit === 'mph');
    $('btn-unit-kmh').classList.toggle('active', unit === 'kmh');

    document.querySelectorAll('.unit-speed-label').forEach((el) => {
      el.textContent = unit === 'mph' ? 'mph' : 'km/h';
    });
    document.querySelectorAll('.unit-small-label').forEach((el) => {
      el.textContent = unit === 'mph' ? 'ft' : 'm';
    });

    const slider = $('speed-slider');
    const numInput = $('speed-number-input');
    if (unit === 'mph') {
      slider.min = '2.2';
      slider.max = '74.6';
      slider.step = '0.2';
      numInput.min = '2.2';
      numInput.max = '74.6';
    } else {
      slider.min = '3.6';
      slider.max = '120.0';
      slider.step = '0.4';
      numInput.min = '3.6';
      numInput.max = '120.0';
    }

    // Update speed preset labels
    const labelsMph = ['Walk 3.1', 'Jog 6.0', 'Bike 12', 'City 35', 'Hwy 70'];
    const labelsKmh = ['Walk 5', 'Jog 9.7', 'Bike 19', 'City 56', 'Hwy 113'];
    document.querySelectorAll('#speed-presets .chip').forEach((chip, i) => {
      chip.textContent = unit === 'mph' ? labelsMph[i] : labelsKmh[i];
    });

    renderHud();
    updateDrawStats();
  }

  // --- Apply State to UI ---
  function applyFullState(data) {
    if (data.simulation) state.sim = data.simulation;
    if (data.fleet) state.fleet = data.fleet;
    if (data.store) state.store = data.store;
    renderHud();
    renderDevices();
    renderStore();
  }

  function applyTelemetry(data) {
    if (data.simulation) state.sim = data.simulation;
    if (data.fleet) state.fleet = data.fleet;
    if (state.sim) {
      const now = performance.now();
      if (now - state.lastSparkTick > 180) {
        state.lastSparkTick = now;
        state.speedHistory.push(Number(state.sim.effective_speed_kmh || 0));
        if (state.speedHistory.length > 60) state.speedHistory.shift();
        drawSparkline();
      }
      if (state.followPos && state.sim.running) {
        state.centerLat = state.sim.position.lat;
        state.centerLng = state.sim.position.lng;
      }
    }
    renderHud();
  }

  function renderHud() {
    const sim = state.sim;
    if (!sim) return;

    const [latStr, lngStr] = formatCoord(sim.position.lat, sim.position.lng);
    $('hud-lat').textContent = latStr;
    $('hud-lng').textContent = lngStr;

    const liveSpeed = kmhToDisplay(Number(sim.effective_speed_kmh));
    $('hud-speed').textContent = liveSpeed.toFixed(1);
    $('sparkline-val').textContent = `${liveSpeed.toFixed(1)} ${state.unit === 'mph' ? 'mph' : 'km/h'}`;

    const hdg = Math.round(sim.heading_deg);
    $('hud-heading').textContent = `${hdg}°`;
    $('hud-cardinal').textContent = cardinalFromDeg(hdg);

    const driftVal = state.unit === 'mph' ? Number(sim.drift_meters) * M_TO_FT : Number(sim.drift_meters);
    $('hud-drift').textContent = driftVal.toFixed(1);

    const pill = $('hud-status-pill');
    const dot = $('hud-dot');
    const statusText = $('hud-status-text');
    if (sim.spoofing_active) {
      pill.classList.remove('inactive');
      dot.classList.add('active');
      statusText.textContent = sim.running ? (sim.paused ? 'Paused' : `Simulating · ${sim.mode.replace('_', ' ')}`) : 'Spoofing Active';
    } else {
      pill.classList.add('inactive');
      dot.classList.remove('active');
      statusText.textContent = 'Real GPS (Reset)';
    }

    if (state.fleet) {
      $('hud-fleet-count').textContent = `${state.fleet.active_count}/${state.fleet.max_devices}`;
      $('tab-device-badge').textContent = state.fleet.devices.length;
      $('fleet-ratio').textContent = `${state.fleet.devices.length} / ${state.fleet.max_devices}`;
    }

    // Realism & speed controls
    $('realism-mult').textContent = `${Number(sim.speed_multiplier).toFixed(2)}×`;
    const baseDisplay = kmhToDisplay(Number(sim.realism.base_speed_kmh));
    if (document.activeElement !== $('speed-number-input')) {
      $('speed-number-input').value = baseDisplay.toFixed(1);
    }
    if (document.activeElement !== $('speed-slider')) {
      $('speed-slider').value = baseDisplay.toFixed(1);
    }
    $('chk-realistic').checked = sim.realism.realistic_mode;
    $('chk-fluctuation').checked = sim.realism.fluctuation_mode;
    $('chk-cooldown').checked = sim.cooldown.enabled;

    // Progress & Playback
    const pct = Number(sim.progress_pct || 0);
    $('progress-fill').style.width = `${pct}%`;
    if (sim.total_distance_m > 0) {
      const loops = sim.loop_mode;
      const loopTxt = loops.kind === 'infinite' ? `Loop ${loops.completed + 1}/∞` : loops.target_count > 1 ? `Loop ${Math.min(loops.completed + 1, loops.target_count)}/${loops.target_count}` : '';
      $('progress-label').textContent = `${pct.toFixed(0)}% · ${formatDist(sim.traveled_distance_m)} / ${formatDist(sim.total_distance_m)} ${loopTxt}`;
      $('eta-label').textContent = sim.running ? `ETA ${formatClock(sim.eta_seconds)}` : 'Arrived';
    } else {
      $('progress-label').textContent = sim.running ? 'Joystick Moving' : 'Idle';
      $('eta-label').textContent = 'ETA --';
    }
    $('btn-pause-resume').textContent = sim.paused ? 'Resume' : 'Pause';

    // Cooldown Banner
    const cd = sim.cooldown;
    const banner = $('cooldown-banner');
    if (cd.enabled && cd.remaining_s > 0) {
      banner.classList.remove('hidden');
      banner.classList.toggle('danger', cd.warning_level === 'cooldown_active');
      $('cooldown-clock').textContent = formatClock(cd.remaining_s);
      $('cooldown-dist').textContent = `Jump distance: ${formatKm(cd.last_jump_distance_km)}`;
    } else {
      banner.classList.add('hidden');
    }

    const totalJumps = Math.max(sim.jump_spots.length, state.activeMode === 'jump_teleport' ? state.draftPoints.length : 0);
    $('jump-queue-label').textContent = `Jump Queue: ${totalJumps} spot${totalJumps === 1 ? '' : 's'}`;
  }

  function drawSparkline() {
    const w = sparkCanvas.width;
    const h = sparkCanvas.height;
    sctx.clearRect(0, 0, w, h);

    const vals = state.speedHistory.map(kmhToDisplay);
    const maxVal = Math.max(10, ...vals) * 1.15;

    // Subtle gridline
    sctx.strokeStyle = '#e2e8f0';
    sctx.lineWidth = 1;
    sctx.beginPath();
    sctx.moveTo(0, h / 2);
    sctx.lineTo(w, h / 2);
    sctx.stroke();

    // Area fill
    sctx.beginPath();
    vals.forEach((v, i) => {
      const x = (i / (vals.length - 1)) * w;
      const y = h - 4 - (v / maxVal) * (h - 8);
      if (i === 0) sctx.moveTo(x, y);
      else sctx.lineTo(x, y);
    });
    sctx.strokeStyle = '#0284c7';
    sctx.lineWidth = 2;
    sctx.stroke();

    sctx.lineTo(w, h);
    sctx.lineTo(0, h);
    sctx.closePath();
    sctx.fillStyle = 'rgba(14, 165, 233, 0.14)';
    sctx.fill();
  }

  function updateDrawStats() {
    const dist = polylineLengthM(state.draftPoints);
    $('draw-stats').textContent = `${state.draftPoints.length} pts · ${formatDist(dist)}`;
  }

  function renderDevices() {
    if (!state.fleet) return;
    const list = $('device-list');
    const select = $('mirror-device-select');
    const prevSel = state.mirrorDeviceId || select.value;

    list.innerHTML = '';
    select.innerHTML = '';

    for (const dev of state.fleet.devices) {
      const card = document.createElement('div');
      card.className = 'item-card';
      card.innerHTML = `
        <input type="checkbox" class="dev-check" ${dev.selected ? 'checked' : ''} title="Sync GPS to this device" />
        <div class="item-main">
          <div class="item-title">${escapeHtml(dev.name)}</div>
          <div class="item-sub">
            <span class="tag ${dev.transport}">${dev.transport}</span>
            ${escapeHtml(dev.os_version)} · ${dev.battery_pct}% · ${dev.latency_ms}ms
          </div>
          <div class="item-sub">${escapeHtml(dev.last_dispatch_status)}</div>
        </div>
        <div class="item-actions">
          <button class="btn btn-sm btn-ghost btn-del-dev" title="Disconnect">✕</button>
        </div>
      `;
      card.querySelector('.dev-check').addEventListener('change', async (e) => {
        const res = await api('/api/devices/toggle', 'POST', { id: dev.id, selected: e.target.checked });
        applyFullState(res);
      });
      card.querySelector('.btn-del-dev').addEventListener('click', async () => {
        const res = await api(`/api/devices/${encodeURIComponent(dev.id)}`, 'DELETE');
        applyFullState(res);
        showToast(`Disconnected ${dev.name}`);
      });
      list.appendChild(card);

      const opt = document.createElement('option');
      opt.value = dev.id;
      opt.textContent = `${dev.name} (${dev.transport.toUpperCase()})`;
      select.appendChild(opt);
    }

    if (prevSel && state.fleet.devices.some((d) => d.id === prevSel)) {
      select.value = prevSel;
      state.mirrorDeviceId = prevSel;
    } else if (state.fleet.devices[0]) {
      select.value = state.fleet.devices[0].id;
      state.mirrorDeviceId = state.fleet.devices[0].id;
    }

    $('chk-ble-relay').checked = !!state.fleet.ble_relay_active;
  }

  function renderStore() {
    if (!state.store) return;

    const rList = $('saved-routes-list');
    rList.innerHTML = '';
    for (const r of state.store.routes) {
      const card = document.createElement('div');
      card.className = 'item-card';
      const spdLabel = `${kmhToDisplay(r.default_speed_kmh).toFixed(1)} ${state.unit === 'mph' ? 'mph' : 'km/h'}`;
      card.innerHTML = `
        <div class="item-main">
          <div class="item-title">${escapeHtml(r.name)}</div>
          <div class="item-sub">${r.points.length} pts · ${spdLabel}</div>
        </div>
        <div class="item-actions">
          <button class="btn btn-sm btn-primary btn-run-route">Run</button>
          <a class="btn btn-sm btn-ghost" href="/api/gpx/export?id=${encodeURIComponent(r.id)}" download="${escapeHtml(r.name)}.gpx">GPX</a>
        </div>
      `;
      card.querySelector('.btn-run-route').addEventListener('click', async () => {
        setMode('multi_spot');
        state.draftPoints = r.points.map((p) => ({ lat: p.lat, lng: p.lng }));
        const res = await api('/api/multi-spot', 'POST', {
          waypoints: r.points,
          loop_kind: $('select-loop-kind').value,
          loop_count: Number($('input-loop-count').value) || 1,
        });
        applyFullState(res);
        centerOn(r.points[0].lat, r.points[0].lng, 15);
        showToast(`Started route: ${r.name}`);
      });
      rList.appendChild(card);
    }

    const fList = $('favorites-list');
    fList.innerHTML = '';
    for (const fav of state.store.favorites) {
      const card = document.createElement('div');
      card.className = 'item-card';
      card.innerHTML = `
        <div class="item-main">
          <div class="item-title">${escapeHtml(fav.name)}</div>
          <div class="item-sub">${fav.coord.lat.toFixed(4)}, ${fav.coord.lng.toFixed(4)}</div>
        </div>
        <div class="item-actions">
          <button class="btn btn-sm btn-primary btn-go-fav">Go</button>
          <button class="btn btn-sm btn-ghost btn-del-fav">✕</button>
        </div>
      `;
      card.querySelector('.btn-go-fav').addEventListener('click', () => teleportTo(fav.coord.lat, fav.coord.lng, fav.name));
      card.querySelector('.btn-del-fav').addEventListener('click', async () => {
        const res = await api(`/api/favorites/${encodeURIComponent(fav.id)}`, 'DELETE');
        applyFullState(res);
      });
      fList.appendChild(card);
    }

    const hList = $('history-list');
    hList.innerHTML = '';
    for (const h of state.store.history.slice(0, 15)) {
      const card = document.createElement('div');
      card.className = 'item-card';
      card.innerHTML = `
        <div class="item-main">
          <div class="item-title">${escapeHtml(h.label)}</div>
          <div class="item-sub">${escapeHtml(h.mode)} · ${h.coord.lat.toFixed(4)}, ${h.coord.lng.toFixed(4)}</div>
        </div>
        <button class="btn btn-sm btn-ghost btn-revisit">Jump</button>
      `;
      card.querySelector('.btn-revisit').addEventListener('click', () => teleportTo(h.coord.lat, h.coord.lng, h.label));
      hList.appendChild(card);
    }

    $('sync-rev').textContent = `Rev ${state.store.sync.revision}`;
    $('sync-workspace-id').value = state.store.sync.workspace_id;
  }

  function centerOn(lat, lng, zoom = null) {
    state.centerLat = lat;
    state.centerLng = lng;
    if (zoom !== null) state.zoom = zoom;
  }

  async function teleportTo(lat, lng, label = null) {
    const res = await api('/api/teleport', 'POST', { lat, lng, label });
    state.pendingTeleport = null;
    centerOn(lat, lng);
    applyFullState(res);
    showToast(`Teleported to ${label || `${lat.toFixed(4)}, ${lng.toFixed(4)}`}`);
  }

  // --- Mode & Layer Management ---
  function setMode(mode) {
    state.activeMode = mode;
    document.querySelectorAll('.mode-btn').forEach((b) => b.classList.toggle('active', b.dataset.mode === mode));
    $('joystick-widget').classList.toggle('hidden', mode !== 'joystick');
    $('jump-controls-box').classList.toggle('hidden', mode !== 'jump_teleport');
    $('draw-toolbar').classList.toggle('hidden', mode !== 'draw_route');

    const inst = $('mode-instruction');
    const primary = $('btn-primary-action');
    const clearBtn = $('btn-clear-draft');

    if (mode === 'teleport') {
      inst.textContent = 'Click anywhere on the map to place a pin, or double-click to teleport instantly.';
      primary.textContent = 'Teleport Here';
      clearBtn.classList.add('hidden');
    } else if (mode === 'jump_teleport') {
      inst.textContent = 'Click multiple spots on the map to build your Jump Queue, then hop instantly between them.';
      primary.textContent = 'Activate Jump Queue';
      clearBtn.classList.remove('hidden');
    } else if (mode === 'two_spot') {
      inst.textContent = 'Click a destination on the map to simulate walking, cycling, or driving from your current spot.';
      primary.textContent = 'Start Two-Spot';
      clearBtn.classList.remove('hidden');
    } else if (mode === 'multi_spot') {
      inst.textContent = 'Click waypoints on the map to plan a custom multi-spot or circle loop route.';
      primary.textContent = 'Start Multi-Spot';
      clearBtn.classList.remove('hidden');
    } else if (mode === 'draw_route') {
      inst.textContent = state.drawTool === 'freehand'
        ? 'Hold and drag on the map to sketch a custom route freehand, or switch to Line Tool for straight segments.'
        : 'Click points on the map to draw straight line segments with live distance preview.';
      primary.textContent = 'Start Drawn Route';
      clearBtn.classList.remove('hidden');
      updateDrawStats();
    } else if (mode === 'joystick') {
      inst.textContent = 'Drag the 360° Joystick or press WASD / Arrow keys to steer live in real time.';
      primary.textContent = 'Toggle Cruise Lock';
      clearBtn.classList.add('hidden');
    }
  }

  function setMapLayer(layer) {
    state.mapLayer = layer;
    document.querySelectorAll('.layer-btn').forEach((b) => b.classList.toggle('active', b.dataset.layer === layer));
    $('hud-layer-badge').textContent = layer.toUpperCase();
  }

  function setDrawTool(tool) {
    state.drawTool = tool;
    $('tool-freehand').classList.toggle('active', tool === 'freehand');
    $('tool-line').classList.toggle('active', tool === 'line');
    if (state.activeMode === 'draw_route') setMode('draw_route');
  }

  // --- Tile Loader (Online Slippy Tiles with Seamless Procedural Fallback) ---
  function getTile(layer, z, x, y) {
    const maxTile = 1 << z;
    if (y < 0 || y >= maxTile) return null;
    const wx = ((x % maxTile) + maxTile) % maxTile;
    const key = `${layer}/${z}/${wx}/${y}`;
    if (state.tileCache.has(key)) return state.tileCache.get(key);

    if (state.tileCache.size > 160) {
      const firstKey = state.tileCache.keys().next().value;
      state.tileCache.delete(firstKey);
    }

    const entry = { img: new Image(), loaded: false, failed: false };
    entry.img.crossOrigin = 'anonymous';
    entry.img.onload = () => { entry.loaded = true; };
    entry.img.onerror = () => { entry.failed = true; };
    entry.img.src = TILE_URLS[layer](z, wx, y);
    state.tileCache.set(key, entry);
    return entry;
  }

  // --- High-DPI Procedural + Tile Multi-Layer Map Renderer ---
  function resizeCanvas() {
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.parentElement.getBoundingClientRect();
    canvas.width = Math.max(1, Math.floor(rect.width * dpr));
    canvas.height = Math.max(1, Math.floor(rect.height * dpr));
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  function hash2d(ix, iy) {
    let n = Math.sin(ix * 127.1 + iy * 311.7) * 43758.5453123;
    return n - Math.floor(n);
  }

  function updateScaleBar() {
    const metersPerPixel = (156543.03392 * Math.cos((state.centerLat * Math.PI) / 180)) / Math.pow(2, state.zoom);
    const barMeters = metersPerPixel * 72;
    $('scale-label').textContent = formatDist(barMeters);
  }

  function drawProceduralBase(w, h) {
    const layer = state.mapLayer;
    const palettes = {
      standard: { bg: '#edf2f7', block: '#e2e9f0', roof: '#d5dfe9', park: '#cbe6cf', water: '#bfe0f7', road: '#ffffff', arterial: '#fde68a', text: '#334155' },
      satellite: { bg: '#1e2c22', block: '#2c3b2f', roof: '#4a5550', park: '#1f4529', water: '#112c47', road: 'rgba(180,190,185,0.42)', arterial: 'rgba(235,220,170,0.55)', text: '#f1f5f9' },
      hybrid: { bg: '#1c2a21', block: '#2a382d', roof: '#47524e', park: '#1c4227', water: '#102a45', road: 'rgba(255,255,255,0.62)', arterial: '#facc15', text: '#ffffff' },
      terrain: { bg: '#ede9dc', block: '#e3decb', roof: '#d7d0b8', park: '#c8dfba', water: '#b8dcf2', road: '#faf8f2', arterial: '#f59e0b', text: '#3f3f46' },
      dark: { bg: '#0b1220', block: '#111c30', roof: '#182640', park: '#0f2922', water: '#091a30', road: '#1e304c', arterial: '#0ea5e9', text: '#cbd5e1' },
    };
    const pal = palettes[layer] || palettes.standard;

    ctx.fillStyle = pal.bg;
    ctx.fillRect(0, 0, w, h);

    const tl = screenToLatLng(0, 0);
    const br = screenToLatLng(w, h);
    const minLat = Math.min(tl.lat, br.lat);
    const maxLat = Math.max(tl.lat, br.lat);
    const minLng = Math.min(tl.lng, br.lng);
    const maxLng = Math.max(tl.lng, br.lng);

    const degStep = state.zoom >= 15.5 ? 0.0015 : state.zoom >= 13.5 ? 0.004 : state.zoom >= 11.5 ? 0.015 : state.zoom >= 8.5 ? 0.12 : 1.5;
    const latStart = Math.floor(minLat / degStep) * degStep;
    const lngStart = Math.floor(minLng / degStep) * degStep;

    if (state.zoom >= 11.0) {
      for (let lat = latStart; lat <= maxLat + degStep; lat += degStep) {
        for (let lng = lngStart; lng <= maxLng + degStep; lng += degStep) {
          const ix = Math.round(lat / degStep);
          const iy = Math.round(lng / degStep);
          const r = hash2d(ix, iy);
          const p1 = latLngToScreen(lat, lng);
          const p2 = latLngToScreen(lat + degStep * 0.88, lng + degStep * 0.88);
          const bw = p2.x - p1.x;
          const bh = p1.y - p2.y;

          if (r < 0.16) {
            ctx.fillStyle = pal.park;
            ctx.fillRect(p1.x, p2.y, bw, bh);
            // Tree canopy texture in satellite/hybrid/terrain
            if (layer === 'satellite' || layer === 'hybrid' || layer === 'terrain') {
              ctx.fillStyle = layer === 'terrain' ? 'rgba(90,140,80,0.22)' : 'rgba(16,80,36,0.55)';
              ctx.beginPath();
              ctx.arc(p1.x + bw * 0.35, p2.y + bh * 0.4, Math.min(bw, bh) * 0.22, 0, Math.PI * 2);
              ctx.arc(p1.x + bw * 0.68, p2.y + bh * 0.62, Math.min(bw, bh) * 0.18, 0, Math.PI * 2);
              ctx.fill();
            }
          } else if (r > 0.88) {
            ctx.fillStyle = pal.water;
            ctx.fillRect(p1.x, p2.y, bw, bh);
          } else {
            ctx.fillStyle = pal.block;
            ctx.fillRect(p1.x + 2, p2.y + 2, Math.max(0, bw - 4), Math.max(0, bh - 4));
            // Building footprints for crisp detail at street zoom
            if (state.zoom >= 14.0 && bw > 22 && bh > 22) {
              ctx.fillStyle = pal.roof;
              const pad = 5;
              ctx.fillRect(p1.x + pad, p2.y + pad, bw * 0.38, bh * 0.36);
              ctx.fillRect(p1.x + bw * 0.52, p2.y + bh * 0.48, bw * 0.36, bh * 0.38);
            }
          }
        }
      }
    }

    // Topographic contour lines for Terrain layer
    if (layer === 'terrain') {
      ctx.strokeStyle = 'rgba(138, 114, 72, 0.28)';
      ctx.lineWidth = 1.2;
      for (let i = 0; i < 6; i++) {
        ctx.beginPath();
        for (let x = 0; x <= w; x += 24) {
          const y = h * (0.15 + i * 0.14) + Math.sin(x * 0.008 + i * 1.3 + state.centerLng * 12) * 26;
          if (x === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
      }
    }

    // Street grid + major arterials
    let idx = 0;
    for (let lat = latStart; lat <= maxLat + degStep; lat += degStep) {
      const p = latLngToScreen(lat, state.centerLng);
      const isArterial = Math.round(lat / degStep) % 4 === 0;
      ctx.strokeStyle = isArterial ? pal.arterial : pal.road;
      ctx.lineWidth = isArterial ? (state.zoom >= 14 ? 4 : 2.2) : (state.zoom >= 14 ? 2 : 1);
      ctx.beginPath();
      ctx.moveTo(0, p.y);
      ctx.lineTo(w, p.y);
      ctx.stroke();
      idx++;
    }
    for (let lng = lngStart; lng <= maxLng + degStep; lng += degStep) {
      const p = latLngToScreen(state.centerLat, lng);
      const isArterial = Math.round(lng / degStep) % 4 === 0;
      ctx.strokeStyle = isArterial ? pal.arterial : pal.road;
      ctx.lineWidth = isArterial ? (state.zoom >= 14 ? 4 : 2.2) : (state.zoom >= 14 ? 2 : 1);
      ctx.beginPath();
      ctx.moveTo(p.x, 0);
      ctx.lineTo(p.x, h);
      ctx.stroke();
    }

    return pal;
  }

  function drawOnlineTiles(w, h) {
    const z = Math.max(2, Math.min(18, Math.round(state.zoom)));
    const scale = Math.pow(2, state.zoom - z);
    const tileSize = 256 * scale;
    const centerWorld = latLngToWorld(state.centerLat, state.centerLng, z);
    const originX = centerWorld.x * scale - w / 2;
    const originY = centerWorld.y * scale - h / 2;

    const startX = Math.floor(originX / tileSize);
    const endX = Math.ceil((originX + w) / tileSize);
    const startY = Math.floor(originY / tileSize);
    const endY = Math.ceil((originY + h) / tileSize);

    for (let tx = startX; tx <= endX; tx++) {
      for (let ty = startY; ty <= endY; ty++) {
        const entry = getTile(state.mapLayer, z, tx, ty);
        if (entry && entry.loaded && !entry.failed) {
          const dx = tx * tileSize - originX;
          const dy = ty * tileSize - originY;
          ctx.drawImage(entry.img, dx, dy, tileSize + 0.5, tileSize + 0.5);
        }
      }
    }
  }

  function drawMap() {
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (w === 0 || h === 0) return;

    const pal = drawProceduralBase(w, h);
    drawOnlineTiles(w, h);
    updateScaleBar();

    // Draw Favorites as crisp labeled pins
    if (state.store && state.store.favorites) {
      for (const fav of state.store.favorites) {
        const pt = latLngToScreen(fav.coord.lat, fav.coord.lng);
        if (pt.x < -50 || pt.x > w + 50 || pt.y < -50 || pt.y > h + 50) continue;
        ctx.fillStyle = '#f59e0b';
        ctx.beginPath();
        ctx.arc(pt.x, pt.y, 5, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = 1.5;
        ctx.stroke();

        const label = fav.name.split(',')[0];
        ctx.font = '700 11px -apple-system, sans-serif';
        ctx.fillStyle = state.mapLayer === 'satellite' || state.mapLayer === 'hybrid' || state.mapLayer === 'dark' ? '#f8fafc' : '#1e293b';
        ctx.fillText(label, pt.x + 8, pt.y + 4);
      }
    }

    // Draw Active Simulation Route Path
    if (state.sim && state.sim.effective_path && state.sim.effective_path.length >= 2) {
      ctx.save();
      ctx.strokeStyle = 'rgba(2, 132, 199, 0.35)';
      ctx.lineWidth = 9;
      ctx.lineJoin = 'round';
      ctx.lineCap = 'round';
      ctx.beginPath();
      state.sim.effective_path.forEach((p, i) => {
        const sp = latLngToScreen(p.lat, p.lng);
        if (i === 0) ctx.moveTo(sp.x, sp.y);
        else ctx.lineTo(sp.x, sp.y);
      });
      ctx.stroke();

      ctx.strokeStyle = '#38bdf8';
      ctx.lineWidth = 3.5;
      ctx.stroke();
      ctx.restore();
    }

    // Draw Draft Waypoints / Drawn Custom Route / Jump Queue
    if (state.draftPoints.length > 0) {
      const isDraw = state.activeMode === 'draw_route';
      const isJump = state.activeMode === 'jump_teleport';
      if (state.draftPoints.length >= 2) {
        ctx.save();
        ctx.strokeStyle = isJump ? '#f59e0b' : isDraw ? '#10b981' : '#0ea5e9';
        ctx.lineWidth = isDraw ? 4 : 3;
        ctx.lineJoin = 'round';
        ctx.lineCap = 'round';
        if (!isDraw) ctx.setLineDash([7, 6]);
        ctx.beginPath();
        state.draftPoints.forEach((p, i) => {
          const sp = latLngToScreen(p.lat, p.lng);
          if (i === 0) ctx.moveTo(sp.x, sp.y);
          else ctx.lineTo(sp.x, sp.y);
        });
        ctx.stroke();
        ctx.restore();
      }

      // Live rubber-band preview line for Line Tool
      if (isDraw && state.drawTool === 'line' && state.cursorLatLng) {
        const last = state.draftPoints[state.draftPoints.length - 1];
        const p1 = latLngToScreen(last.lat, last.lng);
        const p2 = latLngToScreen(state.cursorLatLng.lat, state.cursorLatLng.lng);
        ctx.save();
        ctx.strokeStyle = '#10b981';
        ctx.setLineDash([6, 5]);
        ctx.lineWidth = 2.5;
        ctx.beginPath();
        ctx.moveTo(p1.x, p1.y);
        ctx.lineTo(p2.x, p2.y);
        ctx.stroke();
        ctx.restore();

        const segDist = haversineM(last, state.cursorLatLng);
        const midX = (p1.x + p2.x) / 2;
        const midY = (p1.y + p2.y) / 2;
        const tag = formatDist(segDist);
        ctx.font = '700 11px monospace';
        const tw = ctx.measureText(tag).width + 12;
        ctx.fillStyle = 'rgba(15, 23, 42, 0.88)';
        ctx.fillRect(midX - tw / 2, midY - 11, tw, 20);
        ctx.fillStyle = '#34d399';
        ctx.textAlign = 'center';
        ctx.fillText(tag, midX, midY + 3);
        ctx.textAlign = 'left';
      }

      // Draw waypoint nodes (for freehand draw, only highlight start & end nodes to keep curve clean)
      state.draftPoints.forEach((p, idx) => {
        if (isDraw && state.drawTool === 'freehand' && idx !== 0 && idx !== state.draftPoints.length - 1) return;
        const sp = latLngToScreen(p.lat, p.lng);
        ctx.fillStyle = isJump ? '#d97706' : isDraw ? (idx === 0 ? '#059669' : '#0284c7') : '#0f172a';
        ctx.beginPath();
        ctx.arc(sp.x, sp.y, isDraw ? 8 : 10, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = 2;
        ctx.stroke();

        ctx.fillStyle = '#ffffff';
        ctx.font = '700 10px monospace';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        const label = isDraw && state.drawTool === 'freehand' ? (idx === 0 ? 'S' : 'E') : String(idx + 1);
        ctx.fillText(label, sp.x, sp.y);
        ctx.textAlign = 'left';
        ctx.textBaseline = 'alphabetic';
      });
    }

    // Pending Teleport Pin
    if (state.pendingTeleport) {
      const sp = latLngToScreen(state.pendingTeleport.lat, state.pendingTeleport.lng);
      ctx.fillStyle = '#ef4444';
      ctx.beginPath();
      ctx.arc(sp.x, sp.y, 9, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 2.5;
      ctx.stroke();
    }

    // Live Simulated GPS Position Marker + Heading Cone
    if (state.sim) {
      const pos = latLngToScreen(state.sim.position.lat, state.sim.position.lng);
      const rad = (state.sim.heading_deg - 90) * (Math.PI / 180);

      ctx.fillStyle = state.sim.spoofing_active ? 'rgba(14, 165, 233, 0.22)' : 'rgba(100, 116, 139, 0.18)';
      ctx.beginPath();
      ctx.arc(pos.x, pos.y, 26, 0, Math.PI * 2);
      ctx.fill();

      ctx.save();
      ctx.translate(pos.x, pos.y);
      ctx.rotate(rad);
      ctx.fillStyle = 'rgba(56, 189, 248, 0.34)';
      ctx.beginPath();
      ctx.moveTo(0, 0);
      ctx.arc(0, 0, 38, -0.42, 0.42);
      ctx.closePath();
      ctx.fill();
      ctx.restore();

      ctx.fillStyle = state.sim.spoofing_active ? '#0284c7' : '#64748b';
      ctx.beginPath();
      ctx.arc(pos.x, pos.y, 9.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 3;
      ctx.stroke();
    }

    drawMirrorScreen();
  }

  // --- Built-in Desktop Screen Mirroring Canvas ---
  function drawMirrorScreen() {
    const w = mirrorCanvas.width;
    const h = mirrorCanvas.height;
    mctx.fillStyle = state.mapLayer === 'satellite' || state.mapLayer === 'hybrid' ? '#13241a' : '#0f172a';
    mctx.fillRect(0, 0, w, h);

    mctx.strokeStyle = state.mapLayer === 'satellite' ? 'rgba(255,255,255,0.08)' : '#1e293b';
    mctx.lineWidth = 1;
    const offset = state.sim ? ((state.sim.position.lat * 8000) % 24) : 0;
    const offsetX = state.sim ? ((state.sim.position.lng * 8000) % 24) : 0;
    for (let x = -24; x < w + 24; x += 24) {
      mctx.beginPath();
      mctx.moveTo(x - offsetX, 0);
      mctx.lineTo(x - offsetX, h);
      mctx.stroke();
    }
    for (let y = -24; y < h + 24; y += 24) {
      mctx.beginPath();
      mctx.moveTo(0, y + offset);
      mctx.lineTo(w, y + offset);
      mctx.stroke();
    }

    const cx = w / 2;
    const cy = h / 2;
    mctx.fillStyle = 'rgba(56, 189, 248, 0.24)';
    mctx.beginPath();
    mctx.arc(cx, cy, 34, 0, Math.PI * 2);
    mctx.fill();

    mctx.fillStyle = '#38bdf8';
    mctx.beginPath();
    mctx.arc(cx, cy, 10, 0, Math.PI * 2);
    mctx.fill();
    mctx.strokeStyle = '#ffffff';
    mctx.lineWidth = 2.5;
    mctx.stroke();

    if (state.fleet && state.sim) {
      const dev = state.fleet.devices.find((d) => d.id === state.mirrorDeviceId) || state.fleet.devices[0];
      if (dev) {
        $('mirror-device-name').textContent = dev.name;
        $('mirror-transport-tag').textContent = `${dev.transport.toUpperCase()} · ${dev.latency_ms}ms`;
        $('mirror-battery').textContent = `${dev.battery_pct}%`;
      }
      const spd = kmhToDisplay(Number(state.sim.effective_speed_kmh)).toFixed(1);
      $('mirror-coords').textContent = `${state.sim.position.lat.toFixed(5)}, ${state.sim.position.lng.toFixed(5)} · ${spd} ${state.unit === 'mph' ? 'mph' : 'km/h'}`;
    }
  }

  function animLoop() {
    drawMap();
    requestAnimationFrame(animLoop);
  }

  // --- Map Pointer Interactions (including Freehand & Line Drawing) ---
  canvas.addEventListener('pointerdown', (e) => {
    const rect = canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;

    // Freehand route sketching on left-button drag in Draw Route mode
    if (state.activeMode === 'draw_route' && state.drawTool === 'freehand' && e.button === 0 && !e.shiftKey) {
      state.isSketching = true;
      canvas.setPointerCapture(e.pointerId);
      const coord = screenToLatLng(sx, sy);
      if (state.draftPoints.length === 0) {
        state.draftPoints.push(coord);
      } else {
        const lastScreen = latLngToScreen(state.draftPoints[state.draftPoints.length - 1].lat, state.draftPoints[state.draftPoints.length - 1].lng);
        if (Math.hypot(sx - lastScreen.x, sy - lastScreen.y) > 8) {
          state.draftPoints.push(coord);
        }
      }
      updateDrawStats();
      return;
    }

    state.dragging = true;
    state.dragMoved = false;
    state.dragStartX = e.clientX;
    state.dragStartY = e.clientY;
    state.dragOriginLat = state.centerLat;
    state.dragOriginLng = state.centerLng;
    canvas.setPointerCapture(e.pointerId);
  });

  canvas.addEventListener('pointermove', (e) => {
    const rect = canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const cur = screenToLatLng(sx, sy);
    state.cursorLatLng = cur;
    $('cursor-coords').textContent = `${cur.lat.toFixed(4)}, ${cur.lng.toFixed(4)}`;

    if (state.isSketching) {
      const last = state.draftPoints[state.draftPoints.length - 1];
      const lastSp = latLngToScreen(last.lat, last.lng);
      if (Math.hypot(sx - lastSp.x, sy - lastSp.y) >= 12) {
        state.draftPoints.push(cur);
        updateDrawStats();
      }
      return;
    }

    if (!state.dragging) return;
    const dx = e.clientX - state.dragStartX;
    const dy = e.clientY - state.dragStartY;
    if (Math.hypot(dx, dy) > 4) {
      state.dragMoved = true;
      state.followPos = false;
      const origin = latLngToWorld(state.dragOriginLat, state.dragOriginLng, state.zoom);
      const next = worldToLatLng(origin.x - dx, origin.y - dy, state.zoom);
      state.centerLat = next.lat;
      state.centerLng = next.lng;
    }
  });

  canvas.addEventListener('pointerup', (e) => {
    if (state.isSketching) {
      state.isSketching = false;
      updateDrawStats();
      return;
    }
    if (!state.dragging) return;
    state.dragging = false;
    if (state.dragMoved) return;

    const rect = canvas.getBoundingClientRect();
    const coord = screenToLatLng(e.clientX - rect.left, e.clientY - rect.top);

    if (state.activeMode === 'teleport') {
      state.pendingTeleport = coord;
    } else if (state.activeMode === 'two_spot') {
      const start = state.sim ? state.sim.position : { lat: state.centerLat, lng: state.centerLng };
      state.draftPoints = [{ lat: start.lat, lng: start.lng }, coord];
    } else if (state.activeMode === 'multi_spot' || state.activeMode === 'jump_teleport' || (state.activeMode === 'draw_route' && state.drawTool === 'line')) {
      state.draftPoints.push(coord);
      updateDrawStats();
    }
    renderHud();
  });

  canvas.addEventListener('dblclick', (e) => {
    if (state.activeMode !== 'teleport') return;
    const rect = canvas.getBoundingClientRect();
    const coord = screenToLatLng(e.clientX - rect.left, e.clientY - rect.top);
    teleportTo(coord.lat, coord.lng);
  });

  canvas.addEventListener('wheel', (e) => {
    e.preventDefault();
    const delta = e.deltaY < 0 ? 0.6 : -0.6;
    state.zoom = Math.max(2, Math.min(18, state.zoom + delta));
  }, { passive: false });

  // --- Custom Route Draw Toolbar Actions ---
  $('tool-freehand').addEventListener('click', () => setDrawTool('freehand'));
  $('tool-line').addEventListener('click', () => setDrawTool('line'));

  $('btn-draw-undo').addEventListener('click', () => {
    state.draftPoints.pop();
    updateDrawStats();
  });

  $('btn-draw-reverse').addEventListener('click', () => {
    state.draftPoints.reverse();
    showToast('Route direction reversed');
  });

  $('btn-draw-close').addEventListener('click', () => {
    if (state.draftPoints.length < 2) return showToast('Draw at least 2 points first');
    const first = state.draftPoints[0];
    state.draftPoints.push({ lat: first.lat, lng: first.lng });
    updateDrawStats();
    showToast('Route closed into a circle loop');
  });

  $('btn-draw-smooth').addEventListener('click', () => {
    if (state.draftPoints.length < 3) return showToast('Need at least 3 points to smooth');
    // Chaikin corner-cutting smoothing
    const pts = state.draftPoints;
    const smoothed = [pts[0]];
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[i];
      const p1 = pts[i + 1];
      smoothed.push({ lat: p0.lat * 0.75 + p1.lat * 0.25, lng: p0.lng * 0.75 + p1.lng * 0.25 });
      smoothed.push({ lat: p0.lat * 0.25 + p1.lat * 0.75, lng: p0.lng * 0.25 + p1.lng * 0.75 });
    }
    smoothed.push(pts[pts.length - 1]);
    state.draftPoints = smoothed;
    updateDrawStats();
    showToast(`Smoothed route (${smoothed.length} pts)`);
  });

  // --- Joystick & Keyboard Arrow/WASD Control ---
  const joyPad = $('joystick-pad');
  const joyKnob = $('joystick-knob');

  function sendJoystick(angle, mag, cruise = null) {
    const now = performance.now();
    if (mag > 0.05 && now - state.lastJoySend < 85 && cruise === null) return;
    state.lastJoySend = now;
    $('joy-readout').textContent = mag > 0.05 || $('chk-cruise-lock').checked ? `${Math.round(angle)}° · Moving` : `${Math.round(angle)}° · Idle`;
    api('/api/joystick', 'POST', { angle_deg: angle, magnitude: mag, cruise_lock: cruise }).then(applyTelemetry).catch(() => {});
  }

  function updateKnobFromPointer(e) {
    const rect = joyPad.getBoundingClientRect();
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height / 2;
    const maxR = rect.width / 2 - 22;
    let dx = e.clientX - cx;
    let dy = e.clientY - cy;
    const dist = Math.hypot(dx, dy);
    if (dist > maxR) {
      dx = (dx / dist) * maxR;
      dy = (dy / dist) * maxR;
    }
    joyKnob.style.transform = `translate(calc(-50% + ${dx}px), calc(-50% + ${dy}px))`;
    const mag = Math.min(1, dist / maxR);
    const angle = ((Math.atan2(dx, -dy) * 180) / Math.PI + 360) % 360;
    state.joyAngle = angle;
    state.joyMag = mag;
    state.followPos = true;
    sendJoystick(angle, mag);
  }

  joyPad.addEventListener('pointerdown', (e) => {
    state.joyActive = true;
    joyPad.setPointerCapture(e.pointerId);
    updateKnobFromPointer(e);
  });

  joyPad.addEventListener('pointermove', (e) => {
    if (state.joyActive) updateKnobFromPointer(e);
  });

  joyPad.addEventListener('pointerup', () => {
    if (!state.joyActive) return;
    state.joyActive = false;
    joyKnob.style.transform = 'translate(-50%, -50%)';
    state.joyMag = 0;
    sendJoystick(state.joyAngle, 0);
  });

  $('chk-cruise-lock').addEventListener('change', (e) => {
    sendJoystick(state.joyAngle, e.target.checked ? 1.0 : 0.0, e.target.checked);
  });

  function updateKeyboardJoystick() {
    let x = 0;
    let y = 0;
    if (state.keysDown.has('ArrowUp') || state.keysDown.has('KeyW')) y -= 1;
    if (state.keysDown.has('ArrowDown') || state.keysDown.has('KeyS')) y += 1;
    if (state.keysDown.has('ArrowLeft') || state.keysDown.has('KeyA')) x -= 1;
    if (state.keysDown.has('ArrowRight') || state.keysDown.has('KeyD')) x += 1;
    if (x === 0 && y === 0) {
      joyKnob.style.transform = 'translate(-50%, -50%)';
      sendJoystick(state.joyAngle, 0);
    } else {
      const angle = ((Math.atan2(x, -y) * 180) / Math.PI + 360) % 360;
      state.joyAngle = angle;
      const rad = (angle * Math.PI) / 180;
      joyKnob.style.transform = `translate(calc(-50% + ${Math.sin(rad) * 40}px), calc(-50% + ${-Math.cos(rad) * 40}px))`;
      state.followPos = true;
      sendJoystick(angle, 1.0);
    }
  }

  window.addEventListener('keydown', (e) => {
    if (['INPUT', 'TEXTAREA', 'SELECT'].includes(document.activeElement.tagName)) return;
    if (['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'KeyW', 'KeyA', 'KeyS', 'KeyD'].includes(e.code)) {
      if (state.activeMode !== 'joystick') setMode('joystick');
      e.preventDefault();
      state.keysDown.add(e.code);
      updateKeyboardJoystick();
    }
  });

  window.addEventListener('keyup', (e) => {
    if (state.keysDown.delete(e.code)) {
      updateKeyboardJoystick();
    }
  });

  // --- Wire UI Controls ---
  document.querySelectorAll('.mode-btn').forEach((btn) => {
    btn.addEventListener('click', () => setMode(btn.dataset.mode));
  });

  document.querySelectorAll('.layer-btn').forEach((btn) => {
    btn.addEventListener('click', () => setMapLayer(btn.dataset.layer));
  });

  $('btn-unit-mph').addEventListener('click', () => setUnit('mph'));
  $('btn-unit-kmh').addEventListener('click', () => setUnit('kmh'));

  document.querySelectorAll('.tab-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.tab-btn').forEach((b) => b.classList.remove('active'));
      document.querySelectorAll('.tab-panel').forEach((p) => p.classList.remove('active'));
      btn.classList.add('active');
      $(`panel-${btn.dataset.tab}`).classList.add('active');
    });
  });

  $('btn-primary-action').addEventListener('click', async () => {
    try {
      if (state.activeMode === 'teleport') {
        const target = state.pendingTeleport || { lat: state.centerLat, lng: state.centerLng };
        await teleportTo(target.lat, target.lng);
      } else if (state.activeMode === 'jump_teleport') {
        if (state.draftPoints.length === 0) return showToast('Click spots on the map first');
        const res = await api('/api/jump-spots', 'POST', {
          spots: state.draftPoints,
          auto_jump: $('chk-auto-jump').checked,
        });
        applyFullState(res);
        const jumped = await api('/api/jump', 'POST', { action: 'index', index: 0 });
        applyFullState(jumped);
        showToast(`Jump Queue active (${state.draftPoints.length} spots)`);
      } else if (state.activeMode === 'two_spot') {
        if (state.draftPoints.length < 2) return showToast('Click a destination point on the map');
        const res = await api('/api/two-spot', 'POST', {
          start: state.draftPoints[0],
          end: state.draftPoints[1],
          profile: $('select-profile').value,
          loop_kind: $('select-loop-kind').value,
          loop_count: Number($('input-loop-count').value) || 1,
        });
        state.followPos = true;
        applyFullState(res);
        showToast('Two-Spot simulation started');
      } else if (state.activeMode === 'multi_spot' || state.activeMode === 'draw_route') {
        if (state.draftPoints.length < 2) return showToast('Draw or click at least 2 points on the map');
        const res = await api('/api/multi-spot', 'POST', {
          waypoints: state.draftPoints,
          loop_kind: $('select-loop-kind').value,
          loop_count: Number($('input-loop-count').value) || 1,
        });
        state.followPos = true;
        applyFullState(res);
        showToast(`Custom route started (${state.draftPoints.length} pts · ${formatDist(polylineLengthM(state.draftPoints))})`);
      } else if (state.activeMode === 'joystick') {
        const chk = $('chk-cruise-lock');
        chk.checked = !chk.checked;
        sendJoystick(state.joyAngle, chk.checked ? 1.0 : 0.0, chk.checked);
      }
    } catch (e) {
      showToast(e.message);
    }
  });

  $('btn-clear-draft').addEventListener('click', () => {
    state.draftPoints = [];
    state.pendingTeleport = null;
    updateDrawStats();
    renderHud();
  });

  $('btn-bookmark-here').addEventListener('click', async () => {
    const pos = state.pendingTeleport || (state.sim ? state.sim.position : { lat: state.centerLat, lng: state.centerLng });
    const name = prompt('Favorite Spot Name:', `Spot ${pos.lat.toFixed(3)}, ${pos.lng.toFixed(3)}`);
    if (!name) return;
    const res = await api('/api/favorites', 'POST', { name, lat: pos.lat, lng: pos.lng, category: 'hotspot' });
    applyFullState(res);
    showToast(`Saved "${name}" to Favorites`);
  });

  $('btn-instant-reset').addEventListener('click', async () => {
    const res = await api('/api/control', 'POST', { action: 'reset' });
    applyFullState(res);
    centerOn(res.simulation.position.lat, res.simulation.position.lng);
    showToast('Real GPS location restored across all devices');
  });

  $('btn-mobile-view').addEventListener('click', () => {
    $('app').classList.toggle('mobile-mode');
    setTimeout(resizeCanvas, 50);
  });

  $('btn-zoom-in').addEventListener('click', () => { state.zoom = Math.min(18, state.zoom + 1); });
  $('btn-zoom-out').addEventListener('click', () => { state.zoom = Math.max(2, state.zoom - 1); });
  $('btn-recenter').addEventListener('click', () => {
    if (state.sim) {
      state.followPos = true;
      centerOn(state.sim.position.lat, state.sim.position.lng);
    }
  });

  // Jump Next / Prev
  $('btn-jump-next').addEventListener('click', async () => {
    const res = await api('/api/jump', 'POST', { action: 'next' });
    applyFullState(res);
    centerOn(res.simulation.position.lat, res.simulation.position.lng);
  });
  $('btn-jump-prev').addEventListener('click', async () => {
    const res = await api('/api/jump', 'POST', { action: 'prev' });
    applyFullState(res);
    centerOn(res.simulation.position.lat, res.simulation.position.lng);
  });

  // Pause / Stop / Cooldown Clear
  $('btn-pause-resume').addEventListener('click', async () => {
    const action = state.sim && state.sim.paused ? 'resume' : 'pause';
    const res = await api('/api/control', 'POST', { action });
    applyFullState(res);
  });
  $('btn-stop-route').addEventListener('click', async () => {
    const res = await api('/api/control', 'POST', { action: 'stop' });
    applyFullState(res);
  });
  $('btn-clear-cooldown').addEventListener('click', async () => {
    const res = await api('/api/cooldown/clear', 'POST', {});
    applyTelemetry(res);
  });

  // Speed (MPH / KM/H) & Realism Controls
  async function updateRealism(patch) {
    const res = await api('/api/realism', 'POST', patch);
    applyTelemetry(res);
  }

  $('speed-slider').addEventListener('input', (e) => {
    $('speed-number-input').value = Number(e.target.value).toFixed(1);
  });
  $('speed-slider').addEventListener('change', (e) => {
    const kmh = displayToKmh(Number(e.target.value));
    updateRealism({ base_speed_kmh: kmh });
  });
  $('speed-number-input').addEventListener('change', (e) => {
    const val = Number(e.target.value);
    if (!Number.isFinite(val)) return;
    $('speed-slider').value = val;
    updateRealism({ base_speed_kmh: displayToKmh(val) });
  });

  document.querySelectorAll('#speed-presets .chip').forEach((chip) => {
    chip.addEventListener('click', () => {
      const kmh = Number(chip.dataset.kmh);
      const disp = kmhToDisplay(kmh);
      $('speed-slider').value = disp.toFixed(1);
      $('speed-number-input').value = disp.toFixed(1);
      updateRealism({ base_speed_kmh: kmh });
    });
  });

  $('chk-realistic').addEventListener('change', (e) => updateRealism({ realistic_mode: e.target.checked }));
  $('chk-fluctuation').addEventListener('change', (e) => updateRealism({ fluctuation_mode: e.target.checked }));
  $('chk-cooldown').addEventListener('change', (e) => updateRealism({ cooldown_enabled: e.target.checked }));

  // Devices & BLE Relay
  $('btn-scan-devices').addEventListener('click', async () => {
    const res = await api('/api/devices/scan', 'POST', {});
    state.fleet = res.fleet;
    renderDevices();
    renderHud();
    showToast(`Scan complete (${res.discovered} new hardware device${res.discovered === 1 ? '' : 's'})`);
  });

  $('btn-add-device').addEventListener('click', async () => {
    const name = $('new-dev-name').value.trim() || 'iPhone 16';
    const platform = $('new-dev-platform').value;
    const transport = $('new-dev-transport').value;
    const address = $('new-dev-addr').value.trim() || 'auto';
    try {
      const res = await api('/api/devices', 'POST', { name, platform, transport, address });
      $('new-dev-name').value = '';
      $('new-dev-addr').value = '';
      applyFullState(res);
      showToast(`Paired ${name} via ${transport.toUpperCase()}`);
    } catch (e) {
      showToast(e.message);
    }
  });

  $('chk-ble-relay').addEventListener('change', async (e) => {
    const res = await api('/api/devices/ble-relay', 'POST', { active: e.target.checked });
    applyFullState(res);
    showToast(e.target.checked ? 'Android BLE Relay enabled' : 'Android BLE Relay paused');
  });

  $('mirror-device-select').addEventListener('change', (e) => {
    state.mirrorDeviceId = e.target.value;
  });

  // GPX Import / Export & Save Route
  $('gpx-file-input').addEventListener('change', async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    const xml = await file.text();
    try {
      const res = await api('/api/gpx/import', 'POST', { xml });
      applyFullState(res.state);
      if (res.route && res.route.points && res.route.points[0]) {
        centerOn(res.route.points[0].lat, res.route.points[0].lng, 15);
      }
      showToast(`Imported GPX: ${res.route.name}`);
    } catch (err) {
      showToast(err.message);
    }
    e.target.value = '';
  });

  $('btn-export-gpx').addEventListener('click', () => {
    window.location.href = '/api/gpx/export';
  });

  $('btn-save-active-route').addEventListener('click', async () => {
    const pts = state.draftPoints.length >= 2 ? state.draftPoints : (state.sim ? state.sim.effective_path : []);
    if (!pts || pts.length < 2) return showToast('Draw or run a route first');
    const name = prompt('Save Route Name:', 'My Drawn Route');
    if (!name) return;
    const kmh = displayToKmh(Number($('speed-slider').value) || 6.7);
    const res = await api('/api/routes', 'POST', {
      name,
      points: pts,
      speed_kmh: kmh,
    });
    applyFullState(res);
    showToast(`Saved route "${name}"`);
  });

  // Cloud Sync Export / Merge
  $('btn-sync-export').addEventListener('click', async () => {
    const vault = await api('/api/sync/export');
    const blob = new Blob([JSON.stringify(vault, null, 2)], { type: 'application/json' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = `${$('sync-workspace-id').value || 'meridian-vault'}.json`;
    a.click();
    showToast('Exported Cloud Sync Vault JSON');
  });

  $('sync-file-input').addEventListener('change', async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    const text = await file.text();
    try {
      const res = await api('/api/sync/import', 'POST', text);
      applyFullState(res.state);
      showToast(`Synced: +${res.added_favorites} favorites, +${res.added_routes} routes`);
    } catch (err) {
      showToast(err.message);
    }
    e.target.value = '';
  });

  // Search & Coordinate Parser
  const searchInput = $('search-input');
  const searchDropdown = $('search-dropdown');

  async function runSearch(q) {
    const res = await api(`/api/search?q=${encodeURIComponent(q)}`);
    searchDropdown.innerHTML = '';
    if (!res.results.length) {
      searchDropdown.classList.add('hidden');
      return;
    }
    for (const item of res.results.slice(0, 8)) {
      const row = document.createElement('div');
      row.className = 'search-item';
      row.innerHTML = `<span>${escapeHtml(item.name)}</span><small>${item.coord.lat.toFixed(4)}, ${item.coord.lng.toFixed(4)}</small>`;
      row.addEventListener('click', () => {
        searchDropdown.classList.add('hidden');
        searchInput.value = item.name;
        teleportTo(item.coord.lat, item.coord.lng, item.name);
      });
      searchDropdown.appendChild(row);
    }
    searchDropdown.classList.remove('hidden');
  }

  searchInput.addEventListener('input', () => runSearch(searchInput.value));
  searchInput.addEventListener('focus', () => runSearch(searchInput.value));
  document.addEventListener('click', (e) => {
    if (!e.target.closest('.search-wrap')) searchDropdown.classList.add('hidden');
  });

  async function submitSearch() {
    const raw = searchInput.value.trim();
    const coordMatch = raw.match(/^\s*(-?\d+(?:\.\d+)?)\s*[, ]\s*(-?\d+(?:\.\d+)?)\s*$/);
    if (coordMatch) {
      searchDropdown.classList.add('hidden');
      await teleportTo(parseFloat(coordMatch[1]), parseFloat(coordMatch[2]));
      return;
    }
    const res = await api(`/api/search?q=${encodeURIComponent(raw)}`);
    if (res.results && res.results[0]) {
      searchDropdown.classList.add('hidden');
      const top = res.results[0];
      await teleportTo(top.coord.lat, top.coord.lng, top.name);
    } else {
      showToast('Enter a city name or lat, lng coordinates');
    }
  }

  $('search-go-btn').addEventListener('click', submitSearch);
  searchInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') submitSearch();
  });

  // --- Boot & SSE Live Stream ---
  async function boot() {
    if (new URLSearchParams(window.location.search).get('view') === 'mobile') {
      $('app').classList.add('mobile-mode');
    }
    resizeCanvas();
    window.addEventListener('resize', resizeCanvas);
    setUnit('mph');

    const initial = await api('/api/state');
    applyFullState(initial);
    if (initial.simulation) {
      centerOn(initial.simulation.position.lat, initial.simulation.position.lng, 15.0);
    }

    const es = new EventSource('/api/events');
    es.onmessage = (ev) => {
      try {
        applyTelemetry(JSON.parse(ev.data));
      } catch (_) {}
    };

    requestAnimationFrame(animLoop);
  }

  boot();
})();
