(() => {
  "use strict";

  const token = new URLSearchParams(window.location.search).get("token") || "";
  const $ = (id) => document.getElementById(id);
  const dom = {
    fatal: $("fatal"),
    statusDot: $("status-dot"),
    runStatus: $("run-status"),
    connection: $("connection-state"),
    tickLabel: $("tick-label"),
    simTime: $("sim-time"),
    scenarioDesc: $("scenario-desc"),
    seedLabel: $("seed-label"),
    scenarioSelect: $("scenario-select"),
    btnLoad: $("btn-load"),
    btnPause: $("btn-pause"),
    btnStep: $("btn-step"),
    btnReset: $("btn-reset"),
    speedSelect: $("speed-select"),
    scenarioFile: $("scenario-file"),
    map: $("map"),
    mapWrap: $("map-wrap"),
    mapTooltip: $("map-tooltip"),
    mapEmpty: $("map-empty"),
    selectedHint: $("selected-hint"),
    traceList: $("trace-list"),
    traceMeta: $("trace-meta"),
    inspector: $("inspector"),
    inspectorEmpty: $("inspector-empty"),
    inspectorKind: $("inspector-kind"),
    listLinks: $("list-links"),
    listNodes: $("list-nodes"),
    listFlows: $("list-flows"),
    toast: $("toast"),
    chartThroughput: $("chart-throughput"),
    chartLatency: $("chart-latency"),
    chartLoss: $("chart-loss"),
  };

  if (!token) {
    dom.fatal.hidden = false;
    return;
  }

  const app = {
    state: null,
    scenarios: [],
    selected: null,
    routes: null,
    routesFetchedAt: 0,
    routesRequest: false,
    animations: [],
    seenTx: new Set(),
    seenDeliveries: new Set(),
    lastStateAt: 0,
    lastTick: -1,
    lastListRender: 0,
    lastTraceRender: 0,
    tab: "links",
    nodeMap: new Map(),
    view: { scale: 1, x: 0, y: 0, width: 1, height: 1 },
    hover: null,
    connected: false,
    fatalShown: false,
    commandPending: false,
    scenarioSignature: null,
    toastTimer: null,
  };

  const numberFormat = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
  const decimalFormat = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });

  function fmtInt(value) {
    return Number.isFinite(value) ? numberFormat.format(value) : "—";
  }

  function fmtDecimal(value, suffix = "") {
    return Number.isFinite(value) ? `${decimalFormat.format(value)}${suffix}` : "—";
  }

  function pct(value) {
    return Number.isFinite(value) ? `${(value * 100).toFixed(1)}%` : "—";
  }

  function setText(id, text) {
    const node = $(id);
    if (node && node.textContent !== text) node.textContent = text;
  }

  function setMetric(id, text, tone) {
    const node = $(id);
    if (!node) return;
    if (node.textContent !== text) node.textContent = text;
    node.classList.remove("accent", "warn", "bad");
    if (tone) node.classList.add(tone);
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function clear(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
  }

  function toast(message, isError = false) {
    dom.toast.textContent = message;
    dom.toast.classList.toggle("error", isError);
    dom.toast.hidden = false;
    if (app.toastTimer) clearTimeout(app.toastTimer);
    app.toastTimer = setTimeout(() => {
      dom.toast.hidden = true;
    }, isError ? 5000 : 2600);
  }

  function fail(message) {
    if (!app.fatalShown) {
      app.fatalShown = true;
      dom.fatal.hidden = false;
      const card = dom.fatal.querySelector(".fatal-card");
      if (card) {
        const title = card.querySelector("h1");
        const body = card.querySelector("p");
        if (title) title.textContent = "Beacon cannot start";
        if (body) body.textContent = message;
      }
    }
  }

  async function api(path, options = {}) {
    const separator = path.includes("?") ? "&" : "?";
    const url = `${path}${separator}token=${encodeURIComponent(token)}`;
    const init = {
      cache: "no-store",
      ...options,
      headers: {
        ...(options.headers || {}),
        ...(options.body ? { "Content-Type": "application/json" } : {}),
      },
    };
    const response = await fetch(url, init);
    const text = await response.text();
    let data;
    try {
      data = text ? JSON.parse(text) : {};
    } catch {
      data = { error: text || `HTTP ${response.status}` };
    }
    if (!response.ok) {
      throw new Error(data.error || `HTTP ${response.status}`);
    }
    return data;
  }

  async function send(command, quiet = false) {
    if (app.commandPending) return null;
    app.commandPending = true;
    try {
      const result = await api("/api/command", {
        method: "POST",
        body: JSON.stringify(command),
      });
      if (!quiet) {
        if (typeof result.changed === "boolean" && !result.changed) {
          toast("No change");
        } else {
          toast(`${command.cmd.replace(/_/g, " ")} accepted`);
        }
      }
      return result;
    } catch (error) {
      toast(error.message || "command failed", true);
      return null;
    } finally {
      app.commandPending = false;
    }
  }

  function nodeName(id) {
    if (id === null || id === undefined) return "—";
    const node = app.nodeMap.get(id);
    return node ? node.name : `N${id}`;
  }

  function nodeLabel(node) {
    return node.name && node.name !== `N${node.id}` ? `${node.name} · ${node.id}` : `N${node.id}`;
  }

  function qualityColor(quality) {
    const q = Math.max(0, Math.min(1, quality));
    const hue = 3 + q * 160;
    return `hsl(${hue.toFixed(0)} 68% ${(42 + q * 14).toFixed(0)}%)`;
  }

  function kindColor(kind, success) {
    if (!success) return "#ef6f6c";
    switch (kind) {
      case "data":
        return "#69f0d3";
      case "rreq":
        return "#f2b65c";
      case "rrep":
        return "#6eb7e8";
      case "rerr":
        return "#ef8a86";
      case "hello":
        return "#7aa0aa";
      default:
        return "#a8c9d0";
    }
  }

  function scenarioLabel(scenario) {
    const key = scenario?.key;
    if (!key) return scenario?.name || "unknown";
    return scenario.name || key;
  }

  async function loadScenarios() {
    try {
      const data = await api("/api/scenarios");
      app.scenarios = Array.isArray(data.scenarios) ? data.scenarios : [];
      const current = dom.scenarioSelect.value;
      clear(dom.scenarioSelect);
      for (const scenario of app.scenarios) {
        const option = el("option", null, scenarioLabel(scenario));
        option.value = scenario.key;
        dom.scenarioSelect.append(option);
      }
      const custom = el("option", null, "Uploaded scenario");
      custom.value = "__custom";
      custom.hidden = true;
      dom.scenarioSelect.append(custom);
      if (current && [...dom.scenarioSelect.options].some((option) => option.value === current)) {
        dom.scenarioSelect.value = current;
      }
    } catch (error) {
      toast(`scenarios: ${error.message}`, true);
    }
  }

  function syncScenarioSelect() {
    if (!app.state) return;
    const key = app.state.scenario_key;
    const signature = key
      ? `key:${key}`
      : `custom:${app.state.scenario.name}:${app.state.scenario.seed}`;
    if (signature === app.scenarioSignature) return;
    app.scenarioSignature = signature;
    if (key && [...dom.scenarioSelect.options].some((option) => option.value === key)) {
      dom.scenarioSelect.value = key;
    } else {
      const custom = dom.scenarioSelect.querySelector('option[value="__custom"]');
      if (custom) {
        custom.hidden = false;
        custom.textContent = `${app.state.scenario.name} (uploaded)`;
        dom.scenarioSelect.value = "__custom";
      }
    }
  }

  function applyState(data) {
    if (!data || data.app !== "beacon" || !Array.isArray(data.nodes)) return;
    const previous = app.state;
    const reset =
      !previous ||
      data.tick < previous.tick ||
      data.scenario?.name !== previous.scenario?.name ||
      data.scenario?.seed !== previous.scenario?.seed;
    app.state = data;
    app.lastStateAt = performance.now();
    app.lastTick = data.tick;
    app.connected = true;
    app.nodeMap = new Map(data.nodes.map((node) => [node.id, node]));
    if (reset) {
      app.animations = [];
      app.seenTx.clear();
      app.seenDeliveries.clear();
      app.routes = null;
      app.routesFetchedAt = 0;
    }
    syncScenarioSelect();
    updateChrome(data);
    updateMetrics(data);
    collectAnimations(data, reset);
    renderInspector();
    renderLists(false);
    renderTrace(false);
    drawCharts();
    if (app.selected && app.selected.type === "node") {
      refreshRoutes(app.selected.id, false);
    }
  }

  function updateChrome(data) {
    const scenario = data.scenario || {};
    const finished = Boolean(data.finished);
    const paused = Boolean(data.paused);
    setText("metric-scenario", data.scenario_key || scenario.name || "custom");
    setText("scenario-desc", scenario.description || "");
    setText("seed-label", Number.isFinite(scenario.seed) ? `seed ${scenario.seed}` : "");
    setText("tick-label", `tick ${fmtInt(data.tick)} / ${fmtInt(scenario.duration_ticks)}`);
    const seconds = Number.isFinite(data.tick) ? (data.tick * 10) / 1000 : 0;
    setText("sim-time", `${seconds.toFixed(1)} s simulated`);
    dom.statusDot.classList.remove("running", "paused", "finished", "error");
    let status = "running";
    if (finished) status = "finished";
    else if (paused) status = "paused";
    dom.statusDot.classList.add(status);
    setText("run-status", finished ? "scenario finished" : paused ? "paused" : "running");
    dom.btnPause.textContent = paused ? "Resume" : "Pause";
    dom.btnPause.setAttribute("aria-pressed", paused ? "true" : "false");
    dom.btnStep.disabled = finished;
    setText("metric-scenario", data.scenario_key || "custom");
    if (Number.isFinite(data.speed)) {
      const value = String(data.speed);
      if ([...dom.speedSelect.options].some((option) => option.value === value)) {
        dom.speedSelect.value = value;
      }
    }
    setText("connection-state", app.connected ? "live · SSE" : "reconnecting…");
    dom.mapEmpty.hidden = true;
    if (scenario.name) document.title = `Beacon · ${scenario.name}`;
  }

  function updateMetrics(data) {
    const metrics = data.metrics || {};
    const history = Array.isArray(data.history) ? data.history : [];
    const lastSample = history.length ? history[history.length - 1] : null;
    const throughput = lastSample
      ? Number(lastSample.throughput) || 0
      : Number(metrics.throughput_per_sec) || 0;
    const ratio = Number.isFinite(metrics.delivery_ratio) ? metrics.delivery_ratio : 0;
    setMetric("metric-delivered", fmtInt(metrics.delivered), "accent");
    setText("metric-offered", `of ${fmtInt(metrics.offered)} offered`);
    setMetric("metric-ratio", pct(ratio), ratio >= 0.9 ? "accent" : ratio >= 0.5 ? "warn" : "bad");
    setMetric("metric-p95", fmtDecimal(metrics.p95_latency_ms, ""), metrics.p95_latency_ms > 500 ? "warn" : null);
    setText("metric-p95", fmtDecimal(metrics.p95_latency_ms, ""));
    setMetric("metric-throughput", fmtDecimal(throughput), "accent");
    setMetric("metric-drops", fmtInt(metrics.dropped_total), metrics.dropped_total > 0 ? "warn" : null);
    setText("metric-duplicates", `${fmtInt(metrics.duplicates)} duplicates`);
    setMetric("metric-repairs", fmtInt(metrics.route?.repairs || 0), (metrics.route?.repairs || 0) > 0 ? "warn" : null);
    setText("metric-rreq", `${fmtInt(metrics.route?.rreq_sent || 0)} requests`);
    setMetric("metric-queue", fmtInt(metrics.queue_depth), metrics.queue_depth > 32 ? "warn" : null);
    setMetric("metric-links", fmtInt(metrics.active_links), "accent");
    setText("metric-quality", `q ${Number(metrics.avg_quality || 0).toFixed(2)}`);
  }

  function collectAnimations(data, reset) {
    const now = performance.now();
    const floor = data.tick - 28;
    const deliveries = Array.isArray(data.recent) ? data.recent : [];
    for (const packet of deliveries) {
      if (!packet.delivered) continue;
      const key = `${packet.tick}:${packet.src}:${packet.dst}:${packet.seq}`;
      if (app.seenDeliveries.has(key)) continue;
      app.seenDeliveries.add(key);
      const node = app.nodeMap.get(packet.dst);
      if (node) {
        app.animations.push({
          type: "pulse",
          x: node.x,
          y: node.y,
          start: now,
          duration: 620,
          color: "#69f0d3",
          failed: false,
        });
      }
    }
    if (app.seenDeliveries.size > 3000) app.seenDeliveries.clear();
    const transmissions = Array.isArray(data.tx) ? data.tx : [];
    for (const tx of transmissions) {
      if (!Number.isFinite(tx.tick) || tx.tick < floor) continue;
      const src = app.nodeMap.get(tx.src);
      if (!src) continue;
      const receivers = Array.isArray(tx.receivers) ? tx.receivers : [];
      if (tx.success && receivers.length > 0) {
        for (const receiver of receivers) {
          const dst = app.nodeMap.get(receiver);
          if (!dst) continue;
          addAnimation(tx, src, dst, now);
        }
      } else if (!tx.success && Number.isFinite(tx.dst)) {
        const dst = app.nodeMap.get(tx.dst);
        if (dst) addAnimation(tx, src, dst, now);
      } else if (tx.success && receivers.length === 0) {
        const key = `${tx.tick}:${tx.src}:${tx.frame}:broadcast`;
        if (!app.seenTx.has(key)) {
          app.seenTx.add(key);
          app.animations.push({
            type: "pulse",
            x: src.x,
            y: src.y,
            start: now,
            duration: 420,
            color: kindColor(tx.kind, tx.success),
            failed: false,
          });
        }
      }
    }
    if (!reset && app.animations.length > 500) {
      app.animations.splice(0, app.animations.length - 500);
    }
  }

  function addAnimation(tx, src, dst, now) {
    const key = `${tx.tick}:${tx.src}:${tx.frame}:${dst.id}`;
    if (app.seenTx.has(key)) return;
    app.seenTx.add(key);
    app.animations.push({
      type: "packet",
      from: { x: src.x, y: src.y },
      to: { x: dst.x, y: dst.y },
      start: now,
      duration: 340,
      color: kindColor(tx.kind, tx.success),
      failed: !tx.success,
      kind: tx.kind,
    });
    if (app.seenTx.size > 8000) {
      // Keep only recent keys; re-animating ancient frames is harmless but
      // clearing bounds memory on very long sessions.
      app.seenTx.clear();
    }
  }

  function renderLists(force) {
    if (!app.state) return;
    const now = performance.now();
    if (!force && now - app.lastListRender < 350) return;
    app.lastListRender = now;
    renderLinks();
    renderNodes();
    renderFlows();
  }

  function rememberScroll(container) {
    return container.scrollTop;
  }

  function restoreScroll(container, value) {
    if (value) container.scrollTop = value;
  }

  function renderLinks() {
    const data = app.state;
    const scroll = rememberScroll(dom.listLinks);
    clear(dom.listLinks);
    const links = (data.links || []).slice().sort((a, b) => {
      if (a.active !== b.active) return a.active ? -1 : 1;
      if (a.cut !== b.cut) return a.cut ? 1 : -1;
      return b.quality - a.quality;
    });
    if (links.length === 0) {
      dom.listLinks.append(el("div", "empty-note", "No usable links in this topology."));
      return;
    }
    for (const link of links) {
      const row = el("div", "list-row");
      row.dataset.role = "link";
      row.dataset.a = String(link.a);
      row.dataset.b = String(link.b);
      const selected =
        app.selected &&
        app.selected.type === "link" &&
        ((app.selected.a === link.a && app.selected.b === link.b) ||
          (app.selected.a === link.b && app.selected.b === link.a));
      if (selected) row.classList.add("selected");
      const main = el("div", "list-main");
      const title = el("div", "list-title");
      title.append(el("span", null, `${nodeName(link.a)} ↔ ${nodeName(link.b)}`));
      title.append(el("span", "node-id", Number(link.quality).toFixed(2)));
      const sub = el(
        "div",
        "list-sub",
        `${Number(link.snr_db).toFixed(1)} dB SNR · ${link.cut ? "cut" : link.active ? "active" : "down"}`
      );
      main.append(title, sub);
      const bar = el("span", "quality-bar");
      const fill = el("i");
      fill.style.width = `${Math.max(4, Math.min(100, Number(link.quality) * 100))}%`;
      fill.style.background = qualityColor(link.quality);
      bar.append(fill);
      const action = el("button", `button tiny ${link.cut ? "" : "danger"}`, link.cut ? "Restore" : "Cut");
      action.type = "button";
      action.dataset.action = link.cut ? "restore" : "cut";
      action.dataset.a = String(link.a);
      action.dataset.b = String(link.b);
      row.append(main, bar, action);
      row.addEventListener("click", (event) => {
        if (event.target.closest("button")) return;
        selectLink(link.a, link.b);
      });
      dom.listLinks.append(row);
    }
    restoreScroll(dom.listLinks, scroll);
  }

  function renderNodes() {
    const data = app.state;
    const scroll = rememberScroll(dom.listNodes);
    clear(dom.listNodes);
    const nodes = (data.nodes || []).slice().sort((a, b) => a.id - b.id);
    for (const node of nodes) {
      const row = el("div", "list-row");
      row.dataset.role = "node";
      row.dataset.id = String(node.id);
      if (app.selected && app.selected.type === "node" && app.selected.id === node.id) {
        row.classList.add("selected");
      }
      const main = el("div", "list-main");
      const title = el("div", "list-title");
      title.append(el("span", null, nodeLabel(node)));
      title.append(el("span", "node-id", `${node.queue} q`));
      const sub = el(
        "div",
        "list-sub",
        `routes ${node.routes} · neighbours ${node.neighbors}${node.alive ? "" : " · failed"}`
      );
      main.append(title, sub);
      const status = el("span", `status-tag ${node.alive ? "up" : "down"}`, node.alive ? "up" : "down");
      const action = el("button", `button tiny ${node.alive ? "danger" : ""}`, node.alive ? "Fail" : "Restore");
      action.type = "button";
      action.dataset.action = node.alive ? "fail" : "restore_node";
      action.dataset.node = String(node.id);
      row.append(main, status, action);
      row.addEventListener("click", (event) => {
        if (event.target.closest("button")) return;
        selectNode(node.id);
      });
      dom.listNodes.append(row);
    }
    restoreScroll(dom.listNodes, scroll);
  }

  function renderFlows() {
    const data = app.state;
    const scroll = rememberScroll(dom.listFlows);
    clear(dom.listFlows);
    const flows = data.flows || [];
    if (flows.length === 0) {
      dom.listFlows.append(el("div", "empty-note", "No traffic flows in this scenario."));
      return;
    }
    for (const flow of flows) {
      const row = el("div", "list-row");
      const main = el("div", "list-main");
      const title = el("div", "list-title");
      title.append(el("span", null, `${nodeName(flow.src)} → ${nodeName(flow.dst)}`));
      const tag = el("span", `status-tag ${flow.active ? "up" : "down"}`, flow.active ? "flowing" : "idle");
      const sub = el(
        "div",
        "list-sub",
        `every ${flow.interval} ticks · ${flow.payload} B · ${flow.start}–${flow.end}`
      );
      main.append(title, sub);
      row.append(main, tag);
      dom.listFlows.append(row);
    }
    restoreScroll(dom.listFlows, scroll);
  }

  function switchTab(name) {
    app.tab = name;
    for (const [key, tab, list] of [
      ["links", $("tab-links"), dom.listLinks],
      ["nodes", $("tab-nodes"), dom.listNodes],
      ["flows", $("tab-flows"), dom.listFlows],
    ]) {
      const active = key === name;
      tab.classList.toggle("active", active);
      tab.setAttribute("aria-selected", active ? "true" : "false");
      list.hidden = !active;
    }
  }

  function selectNode(id) {
    app.selected = { type: "node", id };
    app.routes = null;
    app.routesFetchedAt = 0;
    renderInspector();
    renderLists(true);
    refreshRoutes(id, true);
    dom.selectedHint.hidden = true;
    drawScene(performance.now());
  }

  function selectLink(a, b) {
    app.selected = { type: "link", a, b };
    renderInspector();
    renderLists(true);
    dom.selectedHint.hidden = true;
    drawScene(performance.now());
  }

  function clearSelection() {
    app.selected = null;
    app.routes = null;
    renderInspector();
    renderLists(true);
    drawScene(performance.now());
  }

  function pairKey(a, b) {
    return a < b ? `${a}:${b}` : `${b}:${a}`;
  }

  function findLink(a, b) {
    if (!app.state) return null;
    const key = pairKey(a, b);
    return (app.state.links || []).find((link) => pairKey(link.a, link.b) === key) || null;
  }

  function renderInspector() {
    if (!app.state || !app.selected) {
      dom.inspector.hidden = true;
      dom.inspectorEmpty.hidden = false;
      setText("inspector-kind", "none");
      return;
    }
    dom.inspector.hidden = false;
    dom.inspectorEmpty.hidden = true;
    clear(dom.inspector);
    if (app.selected.type === "node") {
      const node = app.nodeMap.get(app.selected.id);
      if (!node) {
        clearSelection();
        return;
      }
      setText("inspector-kind", "node");
      const title = el("div", "inspector-title");
      const strong = el("strong", null, nodeLabel(node));
      const state = el("span", null, node.alive ? "powered" : "failed");
      title.append(strong, state);
      dom.inspector.append(title);
      const kv = document.createElement("dl");
      kv.className = "kv";
      addKV(kv, "Position", `${Math.round(node.x)}, ${Math.round(node.y)} m`);
      addKV(kv, "Radio", `${node.tx_power_dbm.toFixed(1)} dBm`);
      addKV(kv, "Queue", `${node.queue} frames`);
      addKV(kv, "Routes", String(node.routes));
      addKV(kv, "Neighbours", String(node.neighbors));
      dom.inspector.append(kv);
      const actions = el("div", "action-row");
      const failButton = el("button", `button tiny ${node.alive ? "danger" : ""}`, node.alive ? "Fail node" : "Restore node");
      failButton.type = "button";
      failButton.addEventListener("click", () => send({ cmd: node.alive ? "fail" : "restore_node", node: node.id }));
      const discoverButton = el("button", "button tiny", "Refresh routes");
      discoverButton.type = "button";
      discoverButton.addEventListener("click", () => refreshRoutes(node.id, true));
      actions.append(failButton, discoverButton);
      dom.inspector.append(actions);
      dom.inspector.append(el("div", "subhead", "Route table"));
      if (!app.routes || app.routes.node !== node.id) {
        dom.inspector.append(el("div", "empty-note", "Loading route table…"));
      } else {
        renderRouteTable(dom.inspector, app.routes);
      }
    } else {
      const link = findLink(app.selected.a, app.selected.b);
      if (!link) {
        clearSelection();
        return;
      }
      setText("inspector-kind", "link");
      const title = el("div", "inspector-title");
      title.append(el("strong", null, `${nodeName(link.a)} ↔ ${nodeName(link.b)}`));
      title.append(el("span", null, link.cut ? "cut" : link.active ? "active" : "down"));
      dom.inspector.append(title);
      const kv = document.createElement("dl");
      kv.className = "kv";
      addKV(kv, "Quality", Number(link.quality).toFixed(3));
      addKV(kv, "SNR", `${Number(link.snr_db).toFixed(1)} dB`);
      addKV(kv, "Path loss", `${Number(link.path_loss_db).toFixed(1)} dB`);
      addKV(kv, "Transport", link.active ? "usable" : link.usable ? "disabled" : "out of range");
      dom.inspector.append(kv);
      const actions = el("div", "action-row");
      const action = el("button", `button tiny ${link.cut ? "" : "danger"}`, link.cut ? "Restore link" : "Cut link");
      action.type = "button";
      action.addEventListener("click", () =>
        send({ cmd: link.cut ? "restore" : "cut", a: link.a, b: link.b })
      );
      const focus = el("button", "button tiny", "Select endpoints");
      focus.type = "button";
      focus.addEventListener("click", () => selectNode(link.a));
      actions.append(action, focus);
      dom.inspector.append(actions);
      dom.inspector.append(el("div", "empty-note", "Cutting a link invalidates routes that use it; neighbours advertise the failure and the mesh discovers an alternate path when one exists."));
    }
  }

  function addKV(list, key, value) {
    list.append(el("dt", null, key), el("dd", null, value));
  }

  function renderRouteTable(container, routesData) {
    const routes = Array.isArray(routesData.routes) ? routesData.routes : [];
    if (routes.length === 0) {
      container.append(el("div", "empty-note", "No active route entries yet. Traffic or beacons will populate the table."));
      return;
    }
    const table = el("table", "route-table");
    const head = el("thead");
    const headRow = el("tr");
    for (const label of ["dst", "next", "hops", "cost", "expires"]) {
      headRow.append(el("th", null, label));
    }
    head.append(headRow);
    table.append(head);
    const body = el("tbody");
    for (const route of routes.slice().sort((a, b) => a.dst - b.dst)) {
      const row = el("tr");
      row.append(
        el("td", null, nodeName(route.dst)),
        el("td", null, nodeName(route.next_hop)),
        el("td", null, String(route.hops)),
        el("td", null, String(route.cost)),
        el("td", null, `${route.expires_in}t`)
      );
      body.append(row);
    }
    table.append(body);
    container.append(table);
    const neighbors = Array.isArray(routesData.neighbors) ? routesData.neighbors : [];
    if (neighbors.length > 0) {
      container.append(el("div", "subhead", "Neighbours"));
      const neighborTable = el("table", "route-table");
      const body2 = el("tbody");
      for (const neighbor of neighbors) {
        const row = el("tr");
        row.append(
          el("td", null, nodeName(neighbor.id)),
          el("td", null, `cost ${neighbor.cost}`),
          el("td", null, `heard ${neighbor.last_heard}`)
        );
        body2.append(row);
      }
      neighborTable.append(body2);
      container.append(neighborTable);
    }
  }

  async function refreshRoutes(node, force) {
    if (!app.selected || app.selected.type !== "node" || app.selected.id !== node) return;
    const now = performance.now();
    if (!force && now - app.routesFetchedAt < 900) return;
    if (app.routesRequest) return;
    app.routesRequest = true;
    try {
      const data = await api(`/api/routes?node=${node}`);
      if (app.selected && app.selected.type === "node" && app.selected.id === node) {
        app.routes = data;
        app.routesFetchedAt = performance.now();
        renderInspector();
      }
    } catch {
      // A transient fetch failure is fine; the next state tick retries.
    } finally {
      app.routesRequest = false;
    }
  }

  function renderTrace(force) {
    if (!app.state) return;
    const now = performance.now();
    if (!force && now - app.lastTraceRender < 400) return;
    app.lastTraceRender = now;
    const entries = Array.isArray(app.state.trace) ? app.state.trace.slice(-85) : [];
    const nearBottom =
      dom.traceList.scrollHeight - dom.traceList.scrollTop - dom.traceList.clientHeight < 30;
    clear(dom.traceList);
    if (entries.length === 0) {
      const li = el("li");
      li.append(el("span", "t-tick", "—"), el("span", "t-kind", "idle"), el("span", "t-text", "waiting for traffic"));
      dom.traceList.append(li);
    }
    for (const entry of entries) {
      const li = el("li", `k-${entry.kind}`);
      const tick = el("span", "t-tick", `t${entry.tick}`);
      const kind = el("span", "t-kind", entry.kind);
      const text = el("span", "t-text", traceText(entry));
      li.append(tick, kind, text);
      dom.traceList.append(li);
    }
    setText("trace-meta", `${fmtInt(app.state.trace_total || entries.length)} events`);
    if (nearBottom) dom.traceList.scrollTop = dom.traceList.scrollHeight;
  }

  function traceText(entry) {
    const src = entry.src === null || entry.src === undefined ? "" : nodeName(entry.src);
    const dst = entry.dst === null || entry.dst === undefined ? "" : nodeName(entry.dst);
    const route = src && dst ? `${src} → ${dst} ` : src ? `${src} ` : dst ? `→ ${dst} ` : "";
    const detail = String(entry.detail || "").replace(/_/g, " ");
    if (entry.kind === "tx" || entry.kind === "rx" || entry.kind === "hello") {
      return `${route}${entry.kind} ${detail}`.trim();
    }
    if (entry.kind === "drop" || entry.kind === "collision") {
      return `${route}${detail}`.trim();
    }
    if (entry.kind === "repair" || entry.kind === "rerr") {
      return `${route}${detail}`.trim();
    }
    return `${route}${detail}`.trim();
  }

  function drawCharts() {
    if (!app.state) return;
    const history = Array.isArray(app.state.history) ? app.state.history : [];
    const throughput = history.map((sample) => Number(sample.throughput) || 0);
    const latency = history.map((sample) => Number(sample.p95) || 0);
    const loss = history.map((sample) => {
      const total = (Number(sample.delivered) || 0) + (Number(sample.dropped) || 0);
      return total > 0 ? ((Number(sample.dropped) || 0) / total) * 100 : 0;
    });
    drawChart(dom.chartThroughput, throughput, "#4fd1b7");
    drawChart(dom.chartLatency, latency, "#f2b65c");
    drawChart(dom.chartLoss, loss, "#ef6f6c");
    const lastThroughput = throughput.at(-1) || 0;
    const lastLatency = latency.at(-1) || 0;
    const lastLoss = loss.at(-1) || 0;
    setText("chart-throughput-label", `${lastThroughput.toFixed(2)} pkt/s`);
    setText("chart-latency-label", `${lastLatency.toFixed(0)} ms p95`);
    setText("chart-loss-label", `${lastLoss.toFixed(1)}%`);
  }

  function drawChart(canvas, values, color) {
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.max(10, canvas.clientWidth);
    const height = Math.max(10, canvas.clientHeight);
    if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.strokeStyle = "rgba(120, 148, 156, 0.13)";
    ctx.lineWidth = 1;
    for (let row = 1; row < 4; row += 1) {
      const y = (height / 4) * row;
      ctx.beginPath();
      ctx.moveTo(0, y + 0.5);
      ctx.lineTo(width, y + 0.5);
      ctx.stroke();
    }
    if (values.length === 0) {
      ctx.fillStyle = "#526a71";
      ctx.font = "9px ui-monospace, monospace";
      ctx.fillText("waiting for samples", 8, height / 2 + 3);
      return;
    }
    const max = Math.max(1e-6, ...values);
    const min = 0;
    const span = Math.max(max - min, 1e-6);
    const step = values.length > 1 ? width / (values.length - 1) : width;
    const yFor = (value) => height - 8 - ((value - min) / span) * (height - 16);
    ctx.beginPath();
    values.forEach((value, index) => {
      const x = index * step;
      const y = yFor(value);
      if (index === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.lineWidth = 1.6;
    ctx.strokeStyle = color;
    ctx.stroke();
    ctx.lineTo((values.length - 1) * step, height);
    ctx.lineTo(0, height);
    ctx.closePath();
    const gradient = ctx.createLinearGradient(0, 0, 0, height);
    gradient.addColorStop(0, `${color}33`);
    gradient.addColorStop(1, `${color}00`);
    ctx.fillStyle = gradient;
    ctx.fill();
    const lastX = (values.length - 1) * step;
    const lastY = yFor(values[values.length - 1]);
    ctx.beginPath();
    ctx.arc(lastX, lastY, 2.4, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
  }

  function resizeCanvas() {
    if (!dom.map) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.max(20, dom.mapWrap.clientWidth);
    const height = Math.max(20, dom.mapWrap.clientHeight);
    dom.map.width = Math.round(width * dpr);
    dom.map.height = Math.round(height * dpr);
    dom.map.style.width = `${width}px`;
    dom.map.style.height = `${height}px`;
    const ctx = dom.map.getContext("2d");
    if (ctx) ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  function mapTransform(width, height) {
    const scenario = app.state?.scenario || { width: 1000, height: 700 };
    const marginX = 54;
    const marginY = 48;
    const scale = Math.min(
      (width - marginX * 2) / Math.max(1, scenario.width),
      (height - marginY * 2) / Math.max(1, scenario.height)
    );
    const x = (width - scenario.width * scale) / 2;
    const y = (height - scenario.height * scale) / 2;
    return { scale: Math.max(scale, 0.05), x, y, width, height };
  }

  function worldToScreen(point) {
    return {
      x: app.view.x + point.x * app.view.scale,
      y: app.view.y + point.y * app.view.scale,
    };
  }

  function screenToWorld(x, y) {
    return {
      x: (x - app.view.x) / app.view.scale,
      y: (y - app.view.y) / app.view.scale,
    };
  }

  function drawScene(now) {
    const ctx = dom.map.getContext("2d");
    if (!ctx) return;
    const width = dom.mapWrap.clientWidth;
    const height = dom.mapWrap.clientHeight;
    if (width < 10 || height < 10) return;
    app.view = mapTransform(width, height);
    ctx.clearRect(0, 0, width, height);
    ctx.save();
    ctx.translate(app.view.x, app.view.y);
    ctx.scale(app.view.scale, app.view.scale);
    const scenario = app.state?.scenario || { width: 1000, height: 700 };
    drawGrid(ctx, scenario);
    drawObstacles(ctx);
    drawJammers(ctx, now);
    drawLinks(ctx);
    drawNodes(ctx);
    drawAnimations(ctx, now);
    ctx.restore();
    drawSelectedOverlay(ctx);
  }

  function drawGrid(ctx, scenario) {
    ctx.save();
    ctx.strokeStyle = "rgba(93, 128, 137, 0.09)";
    ctx.lineWidth = 1 / app.view.scale;
    const spacing = 100;
    for (let x = 0; x <= scenario.width; x += spacing) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, scenario.height);
      ctx.stroke();
    }
    for (let y = 0; y <= scenario.height; y += spacing) {
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(scenario.width, y);
      ctx.stroke();
    }
    ctx.strokeStyle = "rgba(120, 160, 168, 0.2)";
    ctx.lineWidth = 1.5 / app.view.scale;
    ctx.strokeRect(0, 0, scenario.width, scenario.height);
    ctx.fillStyle = "rgba(120, 148, 156, 0.36)";
    ctx.font = `${Math.max(7, 8 / app.view.scale)}px ui-monospace, monospace`;
    for (let x = 100; x < scenario.width; x += 200) {
      ctx.fillText(`${x} m`, x + 3, 12 / app.view.scale);
    }
    ctx.restore();
  }

  function drawObstacles(ctx) {
    const obstacles = app.state?.obstacles || [];
    for (const obstacle of obstacles) {
      ctx.save();
      if (obstacle.kind === "rect") {
        ctx.fillStyle = "rgba(132, 154, 160, 0.11)";
        ctx.strokeStyle = "rgba(162, 184, 190, 0.38)";
        ctx.lineWidth = 1.4 / app.view.scale;
        ctx.setLineDash([4 / app.view.scale, 4 / app.view.scale]);
        ctx.fillRect(obstacle.x, obstacle.y, obstacle.w, obstacle.h);
        ctx.strokeRect(obstacle.x, obstacle.y, obstacle.w, obstacle.h);
      } else {
        ctx.fillStyle = "rgba(132, 154, 160, 0.11)";
        ctx.strokeStyle = "rgba(162, 184, 190, 0.38)";
        ctx.lineWidth = 1.4 / app.view.scale;
        ctx.setLineDash([4 / app.view.scale, 4 / app.view.scale]);
        ctx.beginPath();
        ctx.arc(obstacle.x, obstacle.y, obstacle.r, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
      }
      ctx.restore();
    }
  }

  function drawJammers(ctx, now) {
    const tick = app.state?.tick || 0;
    for (const jammer of app.state?.jammers || []) {
      const active = tick >= jammer.start && tick < jammer.end;
      ctx.save();
      ctx.beginPath();
      ctx.arc(jammer.x, jammer.y, jammer.radius, 0, Math.PI * 2);
      ctx.fillStyle = active ? "rgba(239, 111, 108, 0.09)" : "rgba(239, 111, 108, 0.03)";
      ctx.fill();
      ctx.strokeStyle = active ? "rgba(239, 111, 108, 0.6)" : "rgba(239, 111, 108, 0.22)";
      ctx.lineWidth = 1.4 / app.view.scale;
      ctx.setLineDash([6 / app.view.scale, 5 / app.view.scale]);
      ctx.stroke();
      ctx.fillStyle = active ? "#ef8a86" : "rgba(239,111,108,0.4)";
      ctx.font = `${Math.max(8, 9 / app.view.scale)}px ui-monospace, monospace`;
      ctx.fillText(`jammer ${jammer.id}${active ? "" : " idle"}`, jammer.x + 6 / app.view.scale, jammer.y - 6 / app.view.scale);
      ctx.restore();
    }
  }

  function drawLinks(ctx) {
    const links = app.state?.links || [];
    for (const link of links) {
      const a = app.nodeMap.get(link.a);
      const b = app.nodeMap.get(link.b);
      if (!a || !b) continue;
      const selected =
        app.selected &&
        app.selected.type === "link" &&
        pairKey(app.selected.a, app.selected.b) === pairKey(link.a, link.b);
      ctx.save();
      ctx.lineCap = "round";
      if (link.cut) {
        ctx.strokeStyle = "rgba(239, 111, 108, 0.65)";
        ctx.lineWidth = 1.4 / app.view.scale;
        ctx.setLineDash([5 / app.view.scale, 5 / app.view.scale]);
      } else if (!link.active) {
        ctx.strokeStyle = "rgba(120, 148, 156, 0.22)";
        ctx.lineWidth = 1.2 / app.view.scale;
        ctx.setLineDash([3 / app.view.scale, 4 / app.view.scale]);
      } else {
        const quality = Number(link.quality) || 0;
        ctx.strokeStyle = qualityColor(quality);
        ctx.globalAlpha = 0.38 + quality * 0.42;
        ctx.lineWidth = (1.2 + quality * 2.2) / app.view.scale;
        ctx.setLineDash([]);
      }
      if (selected) {
        ctx.globalAlpha = 1;
        ctx.strokeStyle = "#f2b65c";
        ctx.lineWidth = 3.2 / app.view.scale;
        ctx.setLineDash([]);
      }
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
      ctx.restore();
    }
  }

  function drawNodes(ctx) {
    const nodes = app.state?.nodes || [];
    ctx.save();
    for (const node of nodes) {
      const selected = app.selected && app.selected.type === "node" && app.selected.id === node.id;
      const radius = (8.5 + Math.min(4, (node.neighbors || 0) * 0.35)) / app.view.scale;
      if (selected) {
        ctx.beginPath();
        ctx.arc(node.x, node.y, radius + 5 / app.view.scale, 0, Math.PI * 2);
        ctx.strokeStyle = "#f2b65c";
        ctx.lineWidth = 1.6 / app.view.scale;
        ctx.stroke();
      }
      if (node.alive) {
        const glow = ctx.createRadialGradient(node.x, node.y, radius * 0.2, node.x, node.y, radius * 2.4);
        glow.addColorStop(0, "rgba(79, 209, 183, 0.22)");
        glow.addColorStop(1, "rgba(79, 209, 183, 0)");
        ctx.fillStyle = glow;
        ctx.beginPath();
        ctx.arc(node.x, node.y, radius * 2.4, 0, Math.PI * 2);
        ctx.fill();
        ctx.beginPath();
        ctx.arc(node.x, node.y, radius, 0, Math.PI * 2);
        ctx.fillStyle = "#0d2c2c";
        ctx.fill();
        ctx.strokeStyle = "#4fd1b7";
        ctx.lineWidth = 1.6 / app.view.scale;
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(node.x, node.y, radius * 0.36, 0, Math.PI * 2);
        ctx.fillStyle = "#9ff5e0";
        ctx.fill();
        if (node.queue > 0) {
          const fraction = Math.min(1, node.queue / 64);
          ctx.beginPath();
          ctx.arc(node.x, node.y, radius + 2.4 / app.view.scale, -Math.PI / 2, -Math.PI / 2 + fraction * Math.PI * 2);
          ctx.strokeStyle = fraction > 0.7 ? "#f2b65c" : "#6eb7e8";
          ctx.lineWidth = 1.6 / app.view.scale;
          ctx.stroke();
        }
      } else {
        ctx.beginPath();
        ctx.arc(node.x, node.y, radius, 0, Math.PI * 2);
        ctx.fillStyle = "#101a1e";
        ctx.fill();
        ctx.strokeStyle = "rgba(239, 111, 108, 0.72)";
        ctx.lineWidth = 1.5 / app.view.scale;
        ctx.stroke();
        const x = radius * 0.38;
        ctx.beginPath();
        ctx.moveTo(node.x - x, node.y - x);
        ctx.lineTo(node.x + x, node.y + x);
        ctx.moveTo(node.x + x, node.y - x);
        ctx.lineTo(node.x - x, node.y + x);
        ctx.strokeStyle = "#ef6f6c";
        ctx.stroke();
      }
      ctx.fillStyle = node.alive ? "#dcebee" : "#80949a";
      ctx.font = `${Math.max(7, 8.2 / app.view.scale)}px ui-monospace, monospace`;
      ctx.textAlign = "center";
      ctx.fillText(node.name || `N${node.id}`, node.x, node.y - radius - 5 / app.view.scale);
      ctx.textAlign = "start";
    }
    ctx.restore();
  }

  function drawAnimations(ctx, now) {
    for (let index = app.animations.length - 1; index >= 0; index -= 1) {
      const animation = app.animations[index];
      const progress = (now - animation.start) / animation.duration;
      if (progress >= 1) {
        app.animations.splice(index, 1);
        continue;
      }
      const t = Math.max(0, Math.min(1, progress));
      const eased = t * (2 - t);
      ctx.save();
      if (animation.type === "pulse") {
        const radius = 5 + eased * 24;
        ctx.beginPath();
        ctx.arc(animation.x, animation.y, radius / app.view.scale, 0, Math.PI * 2);
        ctx.strokeStyle = animation.color;
        ctx.globalAlpha = (1 - t) * 0.65;
        ctx.lineWidth = 1.5 / app.view.scale;
        ctx.stroke();
      } else {
        const x = animation.from.x + (animation.to.x - animation.from.x) * eased;
        const y = animation.from.y + (animation.to.y - animation.from.y) * eased;
        const radius = 2.6 / app.view.scale;
        ctx.globalAlpha = 0.95;
        ctx.shadowColor = animation.color;
        ctx.shadowBlur = 9;
        ctx.beginPath();
        ctx.arc(x, y, radius, 0, Math.PI * 2);
        ctx.fillStyle = animation.failed ? "#ef6f6c" : animation.color;
        ctx.fill();
        ctx.shadowBlur = 0;
        ctx.globalAlpha = (1 - t) * 0.2;
        ctx.strokeStyle = animation.color;
        ctx.beginPath();
        ctx.moveTo(animation.from.x, animation.from.y);
        ctx.lineTo(x, y);
        ctx.lineWidth = 1.2 / app.view.scale;
        ctx.stroke();
      }
      ctx.restore();
    }
  }

  function drawSelectedOverlay(ctx) {
    if (!app.state || !app.selected) return;
    if (app.selected.type === "link") {
      const link = findLink(app.selected.a, app.selected.b);
      if (!link) return;
      const a = app.nodeMap.get(link.a);
      const b = app.nodeMap.get(link.b);
      if (!a || !b) return;
      const pa = worldToScreen(a);
      const pb = worldToScreen(b);
      ctx.save();
      ctx.strokeStyle = "rgba(242, 182, 92, 0.72)";
      ctx.lineWidth = 1.5;
      ctx.setLineDash([3, 4]);
      ctx.beginPath();
      ctx.moveTo(pa.x, pa.y);
      ctx.lineTo(pb.x, pb.y);
      ctx.stroke();
      ctx.restore();
    }
  }

  function hitTest(clientX, clientY) {
    if (!app.state) return null;
    const rect = dom.map.getBoundingClientRect();
    const sx = clientX - rect.left;
    const sy = clientY - rect.top;
    const world = screenToWorld(sx, sy);
    let bestNode = null;
    let bestDistance = Infinity;
    for (const node of app.state.nodes) {
      const dx = world.x - node.x;
      const dy = world.y - node.y;
      const distance = Math.hypot(dx, dy);
      const radius = Math.max(14 / app.view.scale, 9 + (node.neighbors || 0) * 0.3);
      if (distance < radius && distance < bestDistance) {
        bestDistance = distance;
        bestNode = node;
      }
    }
    if (bestNode) return { type: "node", node: bestNode };
    let bestLink = null;
    let bestLinkDistance = 9 / app.view.scale;
    for (const link of app.state.links || []) {
      const a = app.nodeMap.get(link.a);
      const b = app.nodeMap.get(link.b);
      if (!a || !b) continue;
      const distance = pointSegmentDistance(world.x, world.y, a.x, a.y, b.x, b.y);
      if (distance < bestLinkDistance) {
        bestLinkDistance = distance;
        bestLink = link;
      }
    }
    return bestLink ? { type: "link", link: bestLink } : null;
  }

  function pointSegmentDistance(px, py, ax, ay, bx, by) {
    const dx = bx - ax;
    const dy = by - ay;
    const lengthSq = dx * dx + dy * dy;
    if (lengthSq === 0) return Math.hypot(px - ax, py - ay);
    let t = ((px - ax) * dx + (py - ay) * dy) / lengthSq;
    t = Math.max(0, Math.min(1, t));
    return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
  }

  function updateTooltip(event) {
    const hit = hitTest(event.clientX, event.clientY);
    app.hover = hit;
    if (!hit) {
      dom.mapTooltip.hidden = true;
      dom.map.style.cursor = "crosshair";
      return;
    }
    dom.map.style.cursor = "pointer";
    dom.mapTooltip.hidden = false;
    clear(dom.mapTooltip);
    const rect = dom.map.getBoundingClientRect();
    const x = Math.min(event.clientX - rect.left, rect.width - 220);
    const y = Math.max(0, event.clientY - rect.top - 10);
    dom.mapTooltip.style.left = `${x}px`;
    dom.mapTooltip.style.top = `${y}px`;
    if (hit.type === "node") {
      const node = hit.node;
      const title = el("div");
      const strong = el("strong", null, nodeLabel(node));
      title.append(strong, document.createTextNode(` ${node.alive ? "up" : "failed"}`));
      dom.mapTooltip.append(title);
      dom.mapTooltip.append(el("div", "tip-muted", `${Math.round(node.x)}, ${Math.round(node.y)} m · queue ${node.queue}`));
      dom.mapTooltip.append(el("div", "tip-muted", `${node.routes} routes · ${node.neighbors} neighbours`));
      dom.mapTooltip.append(el("div", "tip-muted", "click for routes"));
    } else {
      const link = hit.link;
      dom.mapTooltip.append(el("div", null, `${nodeName(link.a)} ↔ ${nodeName(link.b)}`));
      dom.mapTooltip.append(
        el("div", "tip-muted", `${link.cut ? "cut" : link.active ? "active" : "down"} · q ${Number(link.quality).toFixed(2)} · ${Number(link.snr_db).toFixed(1)} dB`)
      );
      dom.mapTooltip.append(el("div", "tip-muted", "click to inspect or cut"));
    }
  }

  function handleMapClick(event) {
    const hit = hitTest(event.clientX, event.clientY);
    if (!hit) {
      clearSelection();
      return;
    }
    if (hit.type === "node") selectNode(hit.node.id);
    else selectLink(hit.link.a, hit.link.b);
  }

  // Event wiring -----------------------------------------------------------

  dom.btnPause.addEventListener("click", () => {
    if (!app.state) return;
    send({ cmd: app.state.paused ? "resume" : "pause" });
  });
  dom.btnStep.addEventListener("click", () => send({ cmd: "step" }));
  dom.btnReset.addEventListener("click", () => send({ cmd: "reset" }));
  dom.btnLoad.addEventListener("click", () => {
    const key = dom.scenarioSelect.value;
    if (!key || key === "__custom") {
      toast("Choose a built-in scenario first", true);
      return;
    }
    send({ cmd: "load_key", key });
  });
  dom.speedSelect.addEventListener("change", () => {
    const value = Number(dom.speedSelect.value);
    if (Number.isFinite(value)) send({ cmd: "speed", value }, true);
  });
  dom.scenarioFile.addEventListener("change", async () => {
    const file = dom.scenarioFile.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      const parsed = JSON.parse(text);
      const response = await api("/api/scenario", {
        method: "POST",
        body: JSON.stringify(parsed),
      });
      toast(`Loaded ${parsed.name || response.name || file.name}`);
      dom.scenarioFile.value = "";
      const custom = dom.scenarioSelect.querySelector('option[value="__custom"]');
      if (custom) custom.hidden = false;
    } catch (error) {
      toast(`scenario: ${error.message}`, true);
    }
  });
  $("tab-links").addEventListener("click", () => switchTab("links"));
  $("tab-nodes").addEventListener("click", () => switchTab("nodes"));
  $("tab-flows").addEventListener("click", () => switchTab("flows"));

  dom.listLinks.addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action]");
    if (button) {
      send({
        cmd: button.dataset.action,
        a: Number(button.dataset.a),
        b: Number(button.dataset.b),
      });
      return;
    }
    const row = event.target.closest('[data-role="link"]');
    if (row) selectLink(Number(row.dataset.a), Number(row.dataset.b));
  });
  dom.listNodes.addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action]");
    if (button) {
      send({
        cmd: button.dataset.action,
        node: Number(button.dataset.node),
      });
      return;
    }
    const row = event.target.closest('[data-role="node"]');
    if (row) selectNode(Number(row.dataset.id));
  });

  dom.map.addEventListener("mousemove", updateTooltip);
  dom.map.addEventListener("mouseleave", () => {
    dom.mapTooltip.hidden = true;
    app.hover = null;
  });
  dom.map.addEventListener("click", handleMapClick);

  document.addEventListener("keydown", (event) => {
    const target = event.target;
    if (target && (target.tagName === "INPUT" || target.tagName === "SELECT" || target.tagName === "TEXTAREA")) {
      return;
    }
    if (event.code === "Space") {
      event.preventDefault();
      if (app.state) send({ cmd: app.state.paused ? "resume" : "pause" });
    } else if (event.key === "s" || event.key === "S") {
      event.preventDefault();
      send({ cmd: "step" });
    } else if (event.key === "r" || event.key === "R") {
      event.preventDefault();
      send({ cmd: "reset" });
    }
  });

  const resizeObserver = new ResizeObserver(() => resizeCanvas());
  resizeObserver.observe(dom.mapWrap);
  window.addEventListener("resize", resizeCanvas);

  // State transport --------------------------------------------------------

  async function pollState() {
    try {
      const data = await api("/api/state");
      applyState(data);
      setText("connection-state", app.connected ? "live · polling" : "polling");
    } catch (error) {
      console.error("poll failed", error);
      setText("connection-state", "disconnected");
      const dot = dom.statusDot;
      dot.classList.remove("running", "paused", "finished");
      dot.classList.add("error");
      setText("run-status", "disconnected");
      if (!app.fatalShown && error.message.includes("401")) {
        fail("The Studio rejected this browser's token. Reopen the URL printed by the launcher.");
      }
    }
  }

  function connectStream() {
    if (typeof EventSource === "undefined") {
      setText("connection-state", "stream unsupported");
      return;
    }
    const source = new EventSource(`/api/stream?token=${encodeURIComponent(token)}`);
    source.onopen = () => {
      app.connected = true;
      setText("connection-state", "live · SSE");
    };
    source.onmessage = (event) => {
      try {
        const data = JSON.parse(event.data);
        applyState(data);
      } catch (error) {
        console.error("state update failed", error);
        toast(`state update failed: ${error.message || error}`, true);
      }
    };
    source.onerror = () => {
      app.connected = false;
      setText("connection-state", "stream reconnecting…");
    };
    window.addEventListener("beforeunload", () => source.close());
  }

  async function boot() {
    resizeCanvas();
    await loadScenarios();
    await pollState();
    connectStream();
    setInterval(() => {
      if (document.hidden) return;
      if (performance.now() - app.lastStateAt > 2600) pollState();
    }, 2000);
    requestAnimationFrame(function frame(now) {
      drawScene(now);
      requestAnimationFrame(frame);
    });
  }

  window.__beacon = {
    get state() {
      return app.state;
    },
    selectNode,
    selectLink,
    clearSelection,
    send,
    api,
  };

  boot().catch((error) => {
    toast(error.message || "failed to start", true);
    fail(error.message || "The Studio client could not start.");
  });
})();
