// Small WebView adapter. Rust owns all app state and decisions.
(() => {
  const native = "__TAURI_INTERNALS__" in window || "__TAURI__" in window ||
    !/^https?:$/.test(location.protocol) || /^(tauri|asset)\.localhost$/.test(location.hostname);
  const android = native && "BurnoutBars" in window;
  const demo = native ? null : new URLSearchParams(location.search).get("demo");
  const key = demo ? "burnout.preview." + demo : "burnout";
  const root = document.documentElement;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let audio;

  const queues = {save: Promise.resolve(), timer: Promise.resolve()};
  const serial = (slot, operation) => {
    const result = queues[slot].then(operation);
    queues[slot] = result.catch(() => {});
    return result;
  };

  const pick = () => new Promise((resolve, reject) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".json,application/json";
    input.oncancel = () => resolve({});
    input.onchange = async () => {
      try {
        const file = input.files[0];
        if (!file) return resolve({});
        if (file.size > 20971520) throw Error("Choose a file under 20 MB.");
        resolve({contents: await file.text()});
      } catch (error) { reject(error); }
    };
    input.click();
  });

  // ---------------------------------------------------------------- account

  // The browser build talks to its own origin with an HttpOnly cookie. Phones
  // go through the Rust host, which keeps the session out of this page.
  const wire = async ({method, path, body}) => {
    const response = await fetch(path, {
      method,
      credentials: "same-origin",
      headers: {"X-Burnout-Client": "web", ...(body ? {"Content-Type": "application/json"} : {})},
      body: body ? JSON.stringify(body) : undefined,
      signal: AbortSignal.timeout(path.includes("/nutrition/") ? 60000 : 20000),
    });
    const text = await response.text();
    let json = null;
    try { json = text ? JSON.parse(text) : null; } catch (_) { throw Error("Not the Burnout service"); }
    return {status: response.status, body: json};
  };

  // Sample account for ?demo previews only. Never reachable in the app.
  const sample = async ({method, path, body}) => {
    const wait = ms => new Promise(done => setTimeout(done, ms));
    const reply = (status, body) => ({status, body});
    const me = {user: {id: "demo", email: "sam@example.com", created_at: "2026-11-02T09:00:00Z"},
      entitlements: demo === "1" ? [{feature: "estimates"}] : [], estimates: {used: 3, limit: 40, resets_at: "2026-12-30T00:00:00Z"}};
    if (path === "/v1/config") return reply(200, {min_client: 1, password_reset: true, estimates: true});
    if (path === "/v1/me" && method === "GET") return sessionStorage.demoAccount === "out" || (demo !== "1" && sessionStorage.demoAccount !== "in")
      ? reply(401, {error: {code: "signed_out", message: "Sign in to continue."}}) : reply(200, me);
    if (/\/auth\/(login|register)$/.test(path)) {
      await wait(500);
      if (body.password === "wrong-password") return reply(401, {error: {code: "bad_credentials", message: "That email and password don’t match."}});
      sessionStorage.demoAccount = "in";
      return reply(200, {user: me.user});
    }
    if (path.startsWith("/v1/auth/") || path === "/v1/me") { sessionStorage.demoAccount = "out"; return reply(200, {}); }
    if (path.startsWith("/v1/sync")) return method === "GET"
      ? reply(200, {records: [], cursor: 1, more: false})
      : reply(200, {results: body.changes.map(c => ({status: "ok", kind: c.kind, id: c.id, rev: 1})), cursor: 1});
    if (path === "/v1/nutrition/estimate") {
      await wait(1600);
      const text = (body.text + " " + (body.detail || "")).toLowerCase();
      if (/offline|fail/.test(text)) return reply(503, {error: {code: "estimate_unavailable", message: "Estimates aren’t available right now."}});
      if (/^\s*(stuff|snack|leftovers)\s*$/.test(text)) return reply(200, {status: "unclear", question: "What was in it, and roughly how much?"});
      const n = (kcal, p, c, f) => ({kcal, protein_mg: p * 1000, carbs_mg: c * 1000, fat_mg: f * 1000, fiber_mg: 3000, sugar_mg: 4000, sat_fat_mg: 2000, sodium_mg: 380});
      const items = [{name: "Grilled chicken", amount: "120 g", nutrition: n(198, 37, 0, 4)}, {name: "Wholemeal wrap", amount: "1 large", nutrition: n(210, 7, 34, 5)}, {name: "Yoghurt sauce", amount: "2 tbsp", nutrition: n(63, 2, 3, 5)}];
      return reply(200, {status: "ok", estimate: {name: body.text || "Chicken wrap", items, total: {...n(471, 46, 37, 14), fiber_mg: 9000, sugar_mg: 12000, sat_fat_mg: 6000, sodium_mg: 1140}, confidence: "medium", assumptions: ["One large wrap", "Grilled, not fried"]}});
    }
    return reply(404, {error: {code: "not_found", message: "Not found."}});
  };

  // Offline is not the same as "no service": remember what was true last time
  // so the account returns by itself with the connection.
  const accountInfo = async () => {
    const slot = key + ".service";
    try {
      const {status, body} = await (demo ? sample : wire)({method: "GET", path: "/v1/me"});
      const info = {configured: status === 200 || body?.error?.code === "signed_out", signed_in: status === 200};
      if (!demo && status < 500) localStorage.setItem(slot, JSON.stringify(info));
      return info;
    } catch (_) {
      try { return JSON.parse(localStorage.getItem(slot)) || {configured: false, signed_in: false}; }
      catch (_) { return {configured: false, signed_in: false}; }
    }
  };

  const accountRequest = args => (demo ? sample : wire)(args);

  // ----------------------------------------------------------------- layout

  // Android reports its insets natively. Elsewhere the keyboard is the part of
  // the layout viewport that the visual viewport no longer covers.
  const layout = () => {
    if (android || !window.visualViewport) return;
    const view = window.visualViewport;
    const hidden = view.scale > 1.01 ? 0 : Math.max(0, window.innerHeight - view.height);
    root.style.setProperty("--keyboard", (hidden > 80 ? hidden : 0) + "px");
    if (hidden > 80) window.scrollTo(0, 0);
  };
  const reveal = () => {
    const field = document.activeElement;
    if (field?.matches("input,textarea,select")) field.scrollIntoView({block: "nearest", behavior: "auto"});
  };
  window.visualViewport?.addEventListener("resize", () => { layout(); requestAnimationFrame(reveal); });
  window.visualViewport?.addEventListener("scroll", layout);
  document.addEventListener("focusin", () => setTimeout(reveal, 280));
  // One class for "keyboard open", whoever reported it.
  new MutationObserver(() => {
    const open = parseFloat(root.style.getPropertyValue("--keyboard")) > 40;
    if (root.classList.contains("kb") !== open) root.classList.toggle("kb", open);
  }).observe(root, {attributes: true, attributeFilter: ["style"]});

  // --------------------------------------------------------------- gestures

  const EDGE = 22;
  const top = () => [...document.querySelectorAll(".layer:not(.leaving)")].at(-1);
  const below = element => {
    let node = element.previousElementSibling;
    while (node && (node.classList.contains("leaving") || node.classList.contains("sheet-layer"))) node = node.previousElementSibling;
    return node;
  };
  let swiped = false;
  let gesture = null;

  const settle = (elements, ms) => {
    for (const element of elements) if (element) element.style.transition = reduced.matches ? "none" : `transform ${ms}ms var(--ease), opacity ${ms}ms var(--ease)`;
  };
  const clear = elements => {
    for (const element of elements) if (element) for (const name of ["transition", "transform", "opacity", "animation", "visibility"]) element.style.removeProperty(name);
  };
  const track = (g, x, time) => {
    g.points.push([x, time]);
    while (g.points.length > 2 && time - g.points[0][1] > 90) g.points.shift();
  };
  const speed = g => {
    const [a, b] = [g.points[0], g.points.at(-1)];
    return b[1] > a[1] ? (b[0] - a[0]) / (b[1] - a[1]) : 0;
  };

  const begin = event => {
    if (event.touches.length !== 1) return cancel();
    const touch = event.touches[0], layer = top();
    if (!layer) return;
    const start = {x: touch.clientX, y: touch.clientY, layer, points: [], claimed: false};
    if (layer.classList.contains("sheet-layer")) {
      const panel = layer.querySelector(".sheet");
      if (!panel?.contains(event.target) || event.target.closest("input,textarea,select,[data-own-drag]")) return;
      const scroller = panel.querySelector(".sheet-body");
      const handle = event.target.closest(".sheet-head");
      if (!handle && scroller && scroller.scrollTop > 0) return;
      gesture = {...start, kind: "sheet", panel, scrim: layer.querySelector(".scrim"), size: panel.offsetHeight};
    } else if (!android && touch.clientX <= EDGE && window.BurnoutPlatform.swipeable?.()) {
      gesture = {...start, kind: "edge", under: below(layer), size: innerWidth};
    }
  };
  const move = event => {
    const g = gesture;
    if (!g) return;
    const touch = event.touches[0], dx = touch.clientX - g.x, dy = touch.clientY - g.y;
    const along = g.kind === "edge" ? dx : dy, across = Math.abs(g.kind === "edge" ? dy : dx);
    if (!g.claimed) {
      if (Math.abs(along) < 6 && across < 6) return;
      if (along <= 0 || across > along) { gesture = null; return; }
      g.claimed = true;
      const parts = g.kind === "edge" ? [g.layer, g.under] : [g.panel, g.scrim];
      for (const part of parts) if (part) { part.style.animation = "none"; part.style.transition = "none"; }
      if (g.under) g.under.style.visibility = "visible";
    }
    if (event.cancelable) event.preventDefault();
    const offset = Math.max(0, along), ratio = Math.min(1, offset / g.size);
    track(g, along, event.timeStamp);
    if (g.kind === "edge") {
      g.layer.style.transform = `translate3d(${offset}px,0,0)`;
      if (g.under) g.under.style.transform = `translate3d(${-24 * (1 - ratio)}%,0,0)`;
    } else {
      g.panel.style.transform = `translate3d(0,${offset}px,0)`;
      if (g.scrim) g.scrim.style.opacity = 1 - ratio;
    }
    g.ratio = ratio;
  };
  const finish = () => {
    const g = gesture;
    gesture = null;
    if (!g?.claimed) return;
    const velocity = speed(g), done = velocity > 0.45 || (g.ratio > 0.36 && velocity > -0.2);
    const parts = g.kind === "edge" ? [g.layer, g.under] : [g.panel, g.scrim];
    const home = () => {
      settle(parts, 260);
      parts[0].style.transform = "translate3d(0,0,0)";
      if (g.kind === "edge" && parts[1]) parts[1].style.transform = "translate3d(-24%,0,0)";
      if (g.kind === "sheet" && parts[1]) parts[1].style.opacity = 1;
      setTimeout(() => clear(parts), reduced.matches ? 0 : 270);
    };
    if (!done) return home();
    settle(parts, 220);
    parts[0].style.transform = g.kind === "edge" ? "translate3d(100%,0,0)" : "translate3d(0,100%,0)";
    if (g.kind === "edge" && parts[1]) parts[1].style.transform = "translate3d(0,0,0)";
    if (g.kind === "sheet" && parts[1]) parts[1].style.opacity = 0;
    setTimeout(() => {
      swiped = true;
      history.back();
      // Unsaved work can keep the screen open. Bring it back into place.
      setTimeout(() => {
        swiped = false;
        if (parts[0].isConnected && !parts[0].closest(".leaving")) home(); else clear([parts[1]]);
      }, 60);
    }, reduced.matches ? 0 : 210);
  };
  const cancel = () => { if (gesture?.claimed) { gesture.ratio = 0; gesture.points = [[0, 0], [0, 1]]; finish(); } gesture = null; };
  document.addEventListener("touchstart", begin, {passive: true, capture: true});
  document.addEventListener("touchmove", move, {passive: false, capture: true});
  document.addEventListener("touchend", finish, {capture: true});
  document.addEventListener("touchcancel", cancel, {capture: true});

  // ------------------------------------------------------------------- api

  window.BurnoutPlatform = {
    native: () => native,
    demo: () => demo || "",
    swiped: () => { const was = swiped; swiped = false; return was; },
    calm: () => reduced.matches,
    id: () => {
      const bytes = crypto.getRandomValues(new Uint8Array(16));
      return Array.from(bytes, n => n.toString(16).padStart(2, "0")).join("");
    },
    theme(name, bars) {
      root.dataset.theme = name;
      root.dataset.bars = bars;
      const ground = getComputedStyle(root).getPropertyValue(bars === "dark" && name !== "dark" ? "--panel" : "--ground").trim();
      document.querySelector("meta[name=theme-color]")?.setAttribute("content", ground);
    },
    // Resize before upload: smaller, faster, and without the photo's location.
    async photo(file) {
      const image = await createImageBitmap(file, {imageOrientation: "from-image"});
      const scale = Math.min(1, 1280 / Math.max(image.width, image.height));
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(image.width * scale));
      canvas.height = Math.max(1, Math.round(image.height * scale));
      canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
      image.close();
      for (const quality of [0.82, 0.65, 0.45]) {
        const data = canvas.toDataURL("image/jpeg", quality);
        if (data.length < 2000000) return data;
      }
      throw Error("Photo too large");
    },
    async invoke(command, args) {
      const run = () => window.__TAURI__.core.invoke(command, JSON.parse(args));
      const ordered = /^(save_state|save_restore_point|load_restore_point|save_sync|wipe_account_data|plugin:burnout\|timer_)/.test(command);
      return JSON.stringify((await (ordered ? serial(command.includes("timer_") ? "timer" : "save", run) : run())) ?? null);
    },
    async browser(command, args) {
      if (native) throw Error("Browser storage is disabled.");
      const data = JSON.parse(args);
      switch (command) {
        case "load_state": return JSON.stringify(localStorage.getItem(key));
        case "save_state": localStorage.setItem(key, data.json); break;
        case "save_restore_point": localStorage.setItem(key + ".restore", data.json); break;
        case "load_restore_point": return JSON.stringify(localStorage.getItem(key + ".restore"));
        case "load_sync": return JSON.stringify(localStorage.getItem(key + ".sync"));
        case "save_sync": localStorage.setItem(key + ".sync", data.json); break;
        case "clear_sync": localStorage.removeItem(key + ".sync"); break;
        case "wipe_account_data": for (const end of ["", ".restore", ".sync"]) localStorage.removeItem(key + end); break;
        case "account_info": return JSON.stringify(await accountInfo());
        case "account_request": return JSON.stringify(await accountRequest(data));
        case "account_forget": break;
        case "plugin:burnout|pick_file": return JSON.stringify(await pick());
        case "plugin:burnout|share_file": {
          const url = URL.createObjectURL(new Blob([data.contents], {type: "application/json"}));
          const link = document.createElement("a");
          link.download = data.filename;
          link.href = url;
          link.click();
          setTimeout(() => URL.revokeObjectURL(url), 30000);
          return '{"shared":true}';
        }
        case "app_info": return '{"platform":"browser","ota_configured":false}';
        case "ota_check": return '{"status":"disabled"}';
        case "plugin:burnout|health_status": return '{"status":"unavailable"}';
      }
      return "null";
    },
    ready() {
      requestAnimationFrame(() => requestAnimationFrame(() => {
        if (native) window.__TAURI__.core.invoke("ota_ready").catch(console.error);
      }));
    },
    prime() {
      try {
        audio ||= new (window.AudioContext || window.webkitAudioContext)();
        audio.resume().catch(() => {});
      } catch (_) {}
    },
    cue() {
      if (!audio || document.hidden) return;
      const osc = audio.createOscillator(), gain = audio.createGain();
      const t = audio.currentTime;
      osc.frequency.value = 760;
      gain.gain.setValueAtTime(0, t);
      gain.gain.linearRampToValueAtTime(0.085, t + 0.01);
      gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.28);
      osc.connect(gain).connect(audio.destination);
      osc.start(t); osc.stop(t + 0.3);
    },
    // Move screen-reader focus to the new top layer without scrolling it.
    focusScreen() {
      requestAnimationFrame(() => {
        const layer = top();
        const target = layer?.querySelector(".sheet, .pane:not([hidden]), .screen") || layer;
        if (!layer?.contains(document.activeElement) || document.activeElement === document.body) target?.focus({preventScroll: true});
      });
    },
    scrollTop() {
      document.querySelector(".pane:not([hidden])")?.scrollTo({top: 0, behavior: reduced.matches ? "auto" : "smooth"});
    },
    // Keep a meal that is being worked out, or needs an answer, in sight.
    showLatest() {
      requestAnimationFrame(() => requestAnimationFrame(() => {
        const pane = document.querySelector(".pane:not([hidden])");
        pane?.scrollTo({top: pane.scrollHeight, behavior: reduced.matches ? "auto" : "smooth"});
      }));
    },
    newestWeek() {
      requestAnimationFrame(() => {
        for (const graph of document.querySelectorAll(".graph")) graph.scrollLeft = graph.scrollWidth;
      });
    },
  };
  layout();
})();
