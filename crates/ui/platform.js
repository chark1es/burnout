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
  let painted;
  const firstPaint = new Promise(resolve => { painted = resolve; });
  // Keep the version this document booted with even after a warm activation.
  let info;
  const startupInfo = () => info ??= window.__TAURI__.core.invoke("app_info").then(value => {
    if (!value || typeof value !== "object" || Array.isArray(value)) throw Error("Invalid app info");
    return value;
  }).catch(error => {
    info = null;
    throw error;
  });
  let confirmation;
  let activating = false;
  let retryTimer;
  const retryDelays = [1000, 3000, 10000];
  const confirmStartup = () => {
    if (!native || activating) return Promise.resolve();
    return confirmation ??= firstPaint.then(async () => {
      const {ui_version: expected} = await startupInfo();
      if (!activating) await window.__TAURI__.core.invoke("ota_ready", {expected});
    }).catch(error => {
      confirmation = null;
      clearTimeout(retryTimer);
      if (!activating && retryDelays.length) {
        retryTimer = setTimeout(retryConfirmation, retryDelays.shift());
      }
      throw error;
    });
  };
  // Acknowledgement protects rollback even when automatic checks are off.
  const retryConfirmation = () => {
    if (!document.hidden && !activating && !confirmation) {
      confirmStartup().catch(error => console.error(error));
    }
  };
  if (native) {
    document.addEventListener("visibilitychange", retryConfirmation);
    window.addEventListener("burnout-resume", retryConfirmation);
    window.addEventListener("online", retryConfirmation);
  }
  let otaListener = null;
  let otaActive = null;
  const ensureOtaListener = () => {
    if (otaListener) return otaListener;
    if (!window.__TAURI__?.event?.listen) return Promise.resolve(null);
    const label = window.__TAURI_INTERNALS__?.metadata?.currentWebview?.label || "main";
    otaListener = window.__TAURI__.event.listen(
      "ota-progress",
      ({payload}) => {
        if (!otaActive || !payload || payload.request_id !== otaActive.id) return;
        try { otaActive.onProgress(JSON.stringify(payload)); } catch (_) {}
      },
      {target: {kind: "Webview", label}}
    ).then(unlisten => {
      window.addEventListener("pagehide", () => {
        otaListener = null;
        Promise.resolve().then(() => unlisten()).catch(() => {});
      }, {once: true});
      return unlisten;
    }).catch(() => {
      // Cache failure for this page so rejected listen calls do not accumulate callbacks.
      otaListener = Promise.resolve(null);
      return null;
    });
    return otaListener;
  };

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
    if ("oncancel" in input) {
      input.oncancel = () => resolve({});
    } else {
      // Older browsers return focus without dispatching a cancel event.
      window.addEventListener("focus", () => setTimeout(() => {
        if (!input.files.length) resolve({});
      }, 300), {once: true});
    }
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
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), path.includes("/nutrition/") ? 60000 : 20000);
    try {
      const response = await fetch(path, {
        method,
        credentials: "same-origin",
        headers: {"X-Burnout-Client": "web", ...(body ? {"Content-Type": "application/json"} : {})},
        body: body ? JSON.stringify(body) : undefined,
        signal: controller.signal,
      });
      const text = await response.text();
      let json = null;
      try { json = text ? JSON.parse(text) : null; } catch (_) { throw Error("Not the Burnout service"); }
      return {status: response.status, body: json};
    } finally { clearTimeout(timeout); }
  };

  // Sample account for ?demo previews only. Never reachable in the app.
  let revision = 0, estimated = 3;
  const sample = async ({method, path, body}) => {
    const wait = ms => new Promise(done => setTimeout(done, ms));
    const reply = (status, body) => ({status, body});
    const name = JSON.parse(sessionStorage.demoName || (demo === "1" ? '{"first":"Sam","last":"Rivera"}' : '{"first":"","last":""}'));
    const me = {user: {id: "demo", email: "sam@example.com", name, created_at: "2026-11-02T09:00:00Z"},
      entitlements: demo === "1" ? [{feature: "estimates"}] : [], estimates: {used: estimated, limit: 20, resets_at: new Date(Math.ceil((Date.now() + 1) / 864e5) * 864e5).toISOString()}};
    if (path === "/v1/config") return reply(200, {min_client: 1, sign_in: true, estimates: true});
    if (path === "/v1/me" && method === "GET") return sessionStorage.demoAccount === "out" || (demo !== "1" && sessionStorage.demoAccount !== "in")
      ? reply(401, {error: {code: "signed_out", message: "Sign in to continue."}}) : reply(200, me);
    if (/\/(auth\/code|me\/delete-code)$/.test(path)) {
      await wait(500);
      return reply(200, {challenge: "demo", expires_in_s: 600, resend_in_s: 30});
    }
    if ((path === "/v1/auth/verify" || path === "/v1/me") && body?.code === "00000000")
      return reply(422, {error: {code: "invalid_code", message: "This code is invalid or has expired."}});
    if (path === "/v1/auth/verify") {
      await wait(500);
      sessionStorage.demoAccount = "in";
      return reply(200, {user: me.user});
    }
    if (path === "/v1/me/name") {
      await wait(300);
      sessionStorage.demoName = JSON.stringify(body);
      return reply(200, {...me.user, name: body});
    }
    if (path.startsWith("/v1/auth/") || path === "/v1/me") { sessionStorage.demoAccount = "out"; return reply(200, {}); }
    if (path.startsWith("/v1/sync")) return method === "GET"
      ? reply(200, {generation: "demo", records: [], cursor: revision, more: false})
      : reply(200, {results: body.changes.map(c => ({status: "ok", kind: c.kind, id: c.id, rev: ++revision})), cursor: revision});
    if (path === "/v1/nutrition/estimate") {
      const text = (body.text + " " + (body.detail || "")).toLowerCase();
      await wait(/\bslow\b/.test(text) ? 30000 : 1600);
      if (/offline|fail/.test(text)) return reply(503, {error: {code: "estimate_unavailable", message: "Estimates aren’t available right now."}});
      estimated = Math.min(20, estimated + 1);
      if (/^\s*(stuff|snack|leftovers)\s*$/.test(text)) return reply(200, {status: "unclear", question: "What was in it, and roughly how much?"});
      const n = (kcal, p, c, f) => ({kcal, protein_mg: p * 1000, carbs_mg: c * 1000, fat_mg: f * 1000, fiber_mg: 3000, sugar_mg: 4000, sat_fat_mg: 2000, sodium_mg: 380});
      const items = [{name: "Grilled chicken", amount: "120 g", nutrition: n(198, 37, 0, 4)}, {name: "Wholemeal wrap", amount: "1 large", nutrition: n(210, 7, 34, 5)}, {name: "Yoghurt sauce", amount: "2 tbsp", nutrition: n(63, 2, 3, 5)}];
      const short = body.text.trim().replace(/^i (just )?(had|ate) (like )?/i, "").replace(/ (with|from) .*$/i, "").replace(/ n /g, " and ").replace(/ lol$/i, "");
      return reply(200, {status: "ok", estimate: {name: short ? short[0].toUpperCase() + short.slice(1) : "Chicken wrap", items, total: {...n(471, 46, 37, 14), fiber_mg: 9000, sugar_mg: 12000, sat_fat_mg: 6000, sodium_mg: 1140}, confidence: "medium", assumptions: ["One large wrap", "Grilled, not fried"]}});
    }
    return reply(404, {error: {code: "not_found", message: "Not found."}});
  };

  // Hundredths of a degree, about a kilometre. The exact position stays here.
  const locate = async ask => {
    if (!navigator.geolocation) return {status: "unavailable"};
    // Only the switch in the app may bring up the browser's own question.
    const allowed = await navigator.permissions?.query({name: "geolocation"}).catch(() => null);
    if (!ask && allowed && allowed.state !== "granted") return {status: "denied"};
    return new Promise(done => navigator.geolocation.getCurrentPosition(
      ({coords}) => done({status: "ok", lat: Math.round(coords.latitude * 100), lon: Math.round(coords.longitude * 100)}),
      error => done({status: error.code === 1 ? "denied" : "unavailable"}),
      {enableHighAccuracy: false, maximumAge: 900000, timeout: ask ? 15000 : 4000}));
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
  let covered = null;
  const layout = () => {
    if (android || !window.visualViewport) return;
    const view = window.visualViewport;
    const hidden = view.scale > 1.01 ? 0 : Math.max(0, window.innerHeight - view.height);
    // Every element inherits this. Writing it again restyles the whole page.
    const next = (hidden > 80 ? hidden : 0) + "px";
    if (next !== covered) root.style.setProperty("--keyboard", covered = next);
    if (hidden > 80) window.scrollTo(0, 0);
  };
  // The dock grows over the diary. Keep the latest meals above it as it does.
  const composerField = ".composer textarea, .composer label.field input";
  let following = 0, pinned = false;
  const follow = () => {
    const pane = document.querySelector(".pane:not([hidden])"), until = performance.now() + 520, turn = ++following;
    const step = () => {
      if (turn !== following || !pane) return;
      const left = pane.scrollHeight - pane.clientHeight - pane.scrollTop, over = performance.now() >= until;
      if (left > 0) pane.scrollTop += reduced.matches || over ? left : Math.ceil(left / 6);
      if (!over) requestAnimationFrame(step);
    };
    step();
  };
  // Whoever scrolls away to look something up stays there.
  for (const kind of ["touchmove", "wheel"]) document.addEventListener(kind, ({target}) => {
    if (!target.closest?.(".dock.composing")) { following++; pinned = false; }
  }, {passive: true});
  // Using a shortcut should leave the caret and keyboard where they are.
  document.addEventListener("mousedown", event => {
    const {target} = event;
    if (target.closest(".dock.composing") && !target.closest("textarea,input:not([type=file]),.dock-cancel,.file")) event.preventDefault();
  });
  // A short tray scrolls independently of the diary. Keep the label with its
  // field when both fit, without moving the page or the animated clip.
  const revealInTray = field => {
    const body = field?.closest(".dock-tray-body");
    if (!body) return false;
    if (body.scrollHeight > body.clientHeight) {
      const bounds = body.getBoundingClientRect();
      const label = field.closest(".field")?.getBoundingClientRect();
      const box = label && label.height <= bounds.height ? label : field.getBoundingClientRect();
      // Move the nearer edge. A field spanning the whole tray stays put.
      const top = box.top - bounds.top, bottom = box.bottom - bounds.bottom;
      if (top < 0 && bottom < 0) body.scrollTop += Math.max(top, bottom);
      else if (top > 0 && bottom > 0) body.scrollTop += Math.min(top, bottom);
    }
    return true;
  };
  const reveal = () => {
    const field = document.activeElement;
    if (revealInTray(field)) {
      if (pinned && field.matches(composerField)) follow();
      return;
    }
    if (field?.matches("input,textarea,select")) field.scrollIntoView({block: "nearest", behavior: field.matches(".redo textarea") && !reduced.matches ? "smooth" : "auto"});
  };
  document.addEventListener("focusin", ({target}) => {
    revealInTray(target);
    if (!target.matches(composerField)) return void setTimeout(reveal, 280);
    pinned = true;
    follow();
  });
  // Leptos updates the value on input and when a draft is restored or cleared.
  const autoSize = CSS.supports("field-sizing", "content");
  const fitComposer = field => {
    if (autoSize || !field) return;
    if (!field.value) {
      field.style.height = "";
      return;
    }
    field.style.height = "auto";
    field.style.minHeight = "0px";
    field.style.height = field.scrollHeight + "px";
    field.style.minHeight = "";
  };
  // A viewport resize and a new keyboard inset often arrive in the same frame.
  let resizing = false;
  const resize = () => {
    if (resizing) return;
    resizing = true;
    requestAnimationFrame(() => {
      resizing = false;
      if (!autoSize) fitComposer(document.querySelector(".dock.composing textarea"));
      reveal();
    });
  };
  window.visualViewport?.addEventListener("resize", () => { layout(); resize(); });
  window.visualViewport?.addEventListener("scroll", layout);
  // A wrapped quota can grow the bar or shrink the tray. Keep the field
  // in view in the tray and reserve the whole dock at the end of the diary.
  const traySize = window.ResizeObserver && new ResizeObserver(entries => {
    for (const {target} of entries) {
      const dock = target.closest(".dock.composing");
      if (!dock) continue;
      revealInTray(document.activeElement);
      const foods = document.querySelector(".foods");
      const height = dock.offsetHeight + "px";
      if (foods && foods.style.getPropertyValue("--dock-height") !== height) {
        foods.style.setProperty("--dock-height", height);
        if (pinned && document.activeElement?.matches(composerField)) follow();
      }
      break;
    }
  });
  document.addEventListener("transitionend", ({target, propertyName}) => {
    if (!autoSize && propertyName === "width" && target.matches(".dock.composing")) fitComposer(target.querySelector("textarea"));
    // At max-height the tray itself no longer resizes as the detail unfolds.
    if (propertyName === "grid-template-rows" && target.matches(".composer .reveal")) revealInTray(document.activeElement);
  });
  // One class for "keyboard open", whoever reported it.
  let keyboard;
  new MutationObserver(() => {
    const inset = root.style.getPropertyValue("--keyboard");
    if (keyboard === inset) return;
    keyboard = inset;
    resize();
    const open = parseFloat(inset) > 40;
    if (root.classList.contains("kb") === open) return;
    root.classList.toggle("kb", open);
    if (!open) window.dispatchEvent(new Event("keyboardhidden"));
  }).observe(root, {attributes: true, attributeFilter: ["style"]});

  // --------------------------------------------------------------- gestures

  const EDGE = 22;
  const top = () => document.querySelector(".ota-overlay") || document.querySelector(".layer:not(.covered):not(.leaving)");
  const focusTarget = layer => layer?.querySelector(".discard button, .sheet, .pane:not([hidden]), .screen") || layer;
  // CSS and aria-hidden keep taps and readers out of covered screens.
  if (!("inert" in HTMLElement.prototype)) root.classList.add("no-inert");
  document.addEventListener("focusin", event => {
    if (event.target.closest(".layer.covered,[inert],.pane.sliding[hidden]")) focusTarget(top())?.focus({preventScroll: true});
  }, true);
  document.addEventListener("keydown", event => {
    if (event.key !== "Tab") return;
    const dialog = top();
    if (!dialog?.matches(".discard,.ota-overlay")) return;
    const buttons = [...dialog.querySelectorAll("button:not(:disabled)")];
    event.preventDefault();
    if (!buttons.length) return dialog.focus({preventScroll: true});
    const at = buttons.indexOf(event.target);
    const next = event.shiftKey ? (at <= 0 ? buttons.length - 1 : at - 1) : (at + 1) % buttons.length;
    buttons[next].focus();
  });
  // In a sheet the keyboard goes round: behind it is nothing to reach. Messages
  // come after it on the page and stay part of the round.
  document.addEventListener("keydown", event => {
    const layer = top();
    if (event.key !== "Tab" || !layer?.matches(".sheet-layer") || event.defaultPrevented) return;
    const stops = [...document.querySelectorAll("button,input,textarea,select,summary,a[href]")].filter(el => !el.disabled && el.tabIndex >= 0
      && (layer.contains(el) || el.closest(".notices")) && !el.closest("[inert]") && el.getClientRects().length && getComputedStyle(el).visibility === "visible");
    const at = stops.indexOf(document.activeElement);
    // The sheet itself has the focus as it opens, before its first control.
    const outside = at < 0 && (event.shiftKey || !layer.contains(document.activeElement));
    if (!stops.length || !(outside || at === (event.shiftKey ? 0 : stops.length - 1))) return;
    event.preventDefault();
    stops[event.shiftKey ? stops.length - 1 : 0].focus();
  });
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
    for (const element of elements) if (element) for (const name of ["transition", "transform", "opacity", "animation"]) element.style.removeProperty(name);
  };
  const track = (g, x, time) => {
    g.points.push([x, time]);
    while (g.points.length > 2 && time - g.points[0][1] > 90) g.points.shift();
  };
  const speed = g => {
    const [a, b] = [g.points[0], g.points[g.points.length - 1]];
    return b[1] > a[1] ? (b[0] - a[0]) / (b[1] - a[1]) : 0;
  };

  const begin = event => {
    if (event.touches.length !== 1) return cancel();
    const touch = event.touches[0], layer = top();
    if (!layer || document.querySelector(".busy,.ota-overlay")) return;
    const start = {x: touch.clientX, y: touch.clientY, layer, points: [], claimed: false};
    if (layer.classList.contains("sheet-layer")) {
      const panel = layer.querySelector(".sheet");
      if (!panel?.contains(event.target) || event.target.closest("input,textarea,select,[data-own-drag]")) return;
      // A sheet can hold more than one list, side by side.
      const scroller = event.target.closest(".sheet-body");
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
    if (document.querySelector(".ota-overlay")) return cancel();
    const touch = event.touches[0], dx = touch.clientX - g.x, dy = touch.clientY - g.y;
    const along = g.kind === "edge" ? dx : dy, across = Math.abs(g.kind === "edge" ? dy : dx);
    if (!g.claimed) {
      if (Math.abs(along) < 6 && across < 6) return;
      if (along <= 0 || across > along) { gesture = null; return; }
      g.claimed = true;
      const parts = g.kind === "edge" ? [g.layer, g.under] : [g.panel, g.scrim];
      for (const part of parts) if (part) { part.style.animation = "none"; part.style.transition = "none"; }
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
      settle(parts, 320);
      parts[0].style.transform = "translate3d(0,0,0)";
      if (g.kind === "edge" && parts[1]) parts[1].style.transform = "translate3d(-24%,0,0)";
      if (g.kind === "sheet" && parts[1]) parts[1].style.opacity = 1;
      setTimeout(() => clear(parts), reduced.matches ? 0 : 330);
    };
    if (!done || document.querySelector(".busy,.ota-overlay")) return home();
    // Finish at the speed of the finger, within what still reads as a movement.
    const left = (1 - g.ratio) * g.size, ms = Math.round(Math.min(300, Math.max(130, left / Math.max(velocity, 0.9) * 1.4)));
    settle(parts, ms);
    parts[0].style.transform = g.kind === "edge" ? "translate3d(100%,0,0)" : "translate3d(0,100%,0)";
    if (g.kind === "edge" && parts[1]) parts[1].style.transform = "translate3d(0,0,0)";
    if (g.kind === "sheet" && parts[1]) parts[1].style.opacity = 0;
    setTimeout(() => {
      if (document.querySelector(".busy,.ota-overlay")) return home();
      swiped = true;
      history.back();
      // Unsaved work can keep the screen open. Bring it back into place.
      setTimeout(() => {
        swiped = false;
        if (parts[0].isConnected && !parts[0].closest(".leaving")) home(); else clear([parts[1]]);
      }, 60);
    }, reduced.matches ? 0 : ms - 10);
  };
  const cancel = () => { if (gesture?.claimed) { gesture.ratio = 0; gesture.points = [[0, 0], [0, 1]]; finish(); } gesture = null; };
  document.addEventListener("touchstart", begin, {passive: true, capture: true});
  document.addEventListener("touchend", finish, {capture: true});
  document.addEventListener("touchcancel", cancel, {capture: true});

  // ------------------------------------------------------------------- api

  window.BurnoutPlatform = {
    native: () => native,
    android: () => android,
    demo: () => demo || "",
    // WebKit ignores preventDefault on a listener added during a touch, so
    // this follows the screens instead of the finger.
    draggable(on) {
      document[on ? "addEventListener" : "removeEventListener"]("touchmove", move, {passive: false, capture: true});
    },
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
    async copy(text) {
      try { return await navigator.clipboard.writeText(text); } catch (_) { /* Not offered or refused. */ }
      const field = document.createElement("textarea"), before = document.activeElement;
      field.value = text;
      field.readOnly = true;
      field.style.cssText = "position:fixed;top:0;opacity:0";
      // Inside the sheet, which keeps focus to itself.
      try {
        (before?.closest(".layer") || document.body).append(field);
        field.select();
        if (!document.execCommand("copy")) throw Error("Copy refused");
      } finally {
        field.remove();
        before?.focus?.({preventScroll: true});
      }
    },
    // Words not sent yet, beside the diary they belong to: a demo has its own.
    draft() {
      try { return localStorage.getItem(key + ".draft"); } catch (_) { return null; }
    },
    keepDraft(text) {
      if (text) localStorage.setItem(key + ".draft", text); else localStorage.removeItem(key + ".draft");
    },
    // Resize before upload: smaller, faster, and without the photo's location.
    async photo(file) {
      const image = new Image();
      const url = URL.createObjectURL(file);
      const canvas = document.createElement("canvas");
      try {
        image.src = url;
        await image.decode();
        const scale = Math.min(1, 1280 / Math.max(image.naturalWidth, image.naturalHeight));
        canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
        canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
        canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
      } finally { URL.revokeObjectURL(url); }
      for (const quality of [0.82, 0.65, 0.45]) {
        const data = canvas.toDataURL("image/jpeg", quality);
        if (data.length < 2000000) return data;
      }
      throw Error("Photo too large");
    },
    async otaCheck(onProgress, supportsProgress) {
      if (!native) return '{"status":"disabled"}';
      await confirmStartup();
      if (!supportsProgress) {
        return JSON.stringify((await window.__TAURI__.core.invoke("ota_check", {})) ?? null);
      }
      const subscribed = await ensureOtaListener();
      if (!subscribed) {
        return JSON.stringify((await window.__TAURI__.core.invoke("ota_check", {})) ?? null);
      }
      const requestId = window.BurnoutPlatform.id();
      otaActive = {id: requestId, onProgress};
      try {
        return JSON.stringify((await window.__TAURI__.core.invoke("ota_check", {requestId})) ?? null);
      } finally {
        if (otaActive?.id === requestId) otaActive = null;
      }
    },
    async invoke(command, args) {
      if (command === "plugin:burnout|photo_read" && !android) return "null";
      if (command === "app_info") return JSON.stringify(await startupInfo());
      if (command === "ota_check") await confirmStartup();
      const run = () => window.__TAURI__.core.invoke(command, JSON.parse(args));
      if (command === "ota_apply") {
        activating = true;
        clearTimeout(retryTimer);
        const result = await run();
        // Resume acknowledgements only when the host explicitly kept this page.
        if (result?.status === "retry" || result?.status === "rejected") activating = false;
        return JSON.stringify(result ?? null);
      }
      const ordered = /^(save_state|save_restore_point|load_restore_point|save_sync|wipe_account_data|plugin:burnout\|timer_)/.test(command);
      return JSON.stringify((await (ordered ? serial(command.includes("timer_") ? "timer" : "save", run) : run())) ?? null);
    },
    async browser(command, args) {
      if (native) throw Error("Browser storage is disabled.");
      const data = JSON.parse(args);
      // Stage Undo in the unused slot. The one atomic diary write selects
      // it, even if the tab closes or localStorage runs out of space.
      const slot = () => JSON.parse(localStorage.getItem(key))?._restore === 1;
      const point = second => key + (second ? ".restore.next" : ".restore");
      switch (command) {
        case "load_state": {
          const state = localStorage.getItem(key);
          if (state === null) {
            const meta = JSON.parse(localStorage.getItem(key + ".sync"));
            if (meta?.user_id) localStorage.setItem(key + ".sync", JSON.stringify({
              user_id: meta.user_id, generation: meta.generation, cursor: 0, known: {}, rebuild: "account"
            }));
          }
          return JSON.stringify(state);
        }
        case "save_state": {
          const next = data.restore ? !slot() : slot();
          if (data.restore) localStorage.setItem(point(next), data.restore);
          try {
            localStorage.setItem(key, next ? '{"_restore":1,' + data.json.slice(1) : data.json);
          } catch (error) {
            if (data.restore) localStorage.removeItem(point(next));
            throw error;
          }
          localStorage.removeItem(point(!next));
          break;
        }
        case "save_restore_point": localStorage.setItem(point(slot()), data.json); break;
        case "load_restore_point": return JSON.stringify(localStorage.getItem(point(slot())));
        case "load_sync": return JSON.stringify(localStorage.getItem(key + ".sync"));
        case "save_sync": localStorage.setItem(key + ".sync", data.json); break;
        case "clear_sync": localStorage.removeItem(key + ".sync"); break;
        case "wipe_account_data":
          for (const end of ["", ".restore", ".restore.next", ".sync", ".service", ".draft"]) localStorage.removeItem(key + end);
          break;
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
        case "plugin:burnout|location_read": return JSON.stringify(demo ? {status: "ok", lat: 4552, lon: -12268} : await locate(data.ask));
        case "plugin:burnout|health_status": return '{"status":"unavailable"}';
      }
      return "null";
    },
    ready() {
      requestAnimationFrame(() => requestAnimationFrame(() => painted()));
      confirmStartup().catch(error => console.error(error));
    },
    prime() {
      try {
        if (!audio) audio = new (window.AudioContext || window.webkitAudioContext)();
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
    // Mobile keyboards require focus during the tap, before reactive DOM
    // updates run. Older WebViews also need the inert attribute removed.
    focusComposer() {
      if (!document.querySelector('.pane[data-tab="1"]:not([hidden])')) return;
      const tabs = document.querySelector(".tabs"), dock = tabs?.querySelector(".dock");
      const tray = dock?.querySelector(".dock-tray"), field = tray?.querySelector("textarea");
      if (!field) return;
      tabs.classList.add("composing");
      dock.classList.add("composing");
      tray.inert = false;
      tray.removeAttribute("inert");
      tray.removeAttribute("aria-hidden");
      field.focus({preventScroll: true});
      traySize?.observe(dock);
      const body = tray.querySelector(".dock-tray-body");
      if (body) traySize?.observe(body);
    },
    focusField(detail) {
      if (detail) {
        // Open the mounted field during the tap so iOS can show the keyboard.
        const input = document.querySelector(".layer:not(.covered) .dock.composing .dock-tray .reveal input[type=text]");
        if (!input) return;
        const row = input.closest(".reveal");
        row.removeAttribute("inert");
        row.removeAttribute("aria-hidden");
        row.classList.add("open");
        input.focus({preventScroll: true});
        requestAnimationFrame(() => revealInTray(input));
        return;
      }
      requestAnimationFrame(() => {
        const field = document.querySelector(".layer:not(.covered) .dock.composing .composer textarea");
        field?.focus({preventScroll: true});
        revealInTray(field);
      });
    },
    focusFab() {
      requestAnimationFrame(() => {
        document.querySelector('.pane[data-tab="1"]:not([hidden]) .food-fab:not(.composing)')?.focus({preventScroll: true});
      });
    },
    fitComposer,
    // Move screen-reader focus to the new top layer without scrolling it.
    focusScreen() {
      requestAnimationFrame(() => {
        const layer = top();
        const target = focusTarget(layer);
        if (!layer?.contains(document.activeElement) || document.activeElement === document.body) target?.focus({preventScroll: true});
      });
    },
    // Tabs lie side by side in the order of the dock, and the page moves along
    // with its highlight. The tab being left is already hidden for everyone
    // but the eye. A tap halfway carries on from wherever both pages are.
    // One panel stays while the page under it changes. Its foot travels from the
    // old height to the new one, and what lies below rides along. Everything is
    // read first, so a tap halfway carries on from what is on screen.
    slide(from, to) {
      const pane = tab => document.querySelector(`.pane[data-tab="${tab}"]`);
      const [out, into, tide] = [pane(from), pane(to), document.querySelector(".tide")];
      if (!out || !into || !tide || reduced.matches) return;
      const MS = 560, SHIFT = 36, way = Math.sign(to - from);
      const ease = getComputedStyle(root).getPropertyValue("--ease").trim();
      const fresh = !into.classList.contains("sliding");
      out.classList.add("sliding");
      into.classList.add("sliding");
      // Still in sight, but already gone for a screen reader.
      out.setAttribute("aria-hidden", "true");
      into.removeAttribute("aria-hidden");
      if (out.contains(document.activeElement)) into.focus({preventScroll: true});

      const foot = el => el ? el.getBoundingClientRect().bottom : 0;
      const edge = el => Math.max(foot(el.querySelector(".strip")), foot(el.querySelector(".hero")));
      const [left, right] = [edge(out), edge(into)];
      const start = tide.classList.contains("on") ? foot(tide) : left;
      const now = el => {
        const style = getComputedStyle(el), at = new DOMMatrix(style.transform);
        return {x: at.m41, y: at.m42, o: Number(style.opacity)};
      };
      // Each page moves as one piece, or a long list costs a layer per row.
      const cols = [out, into].map(el => el.querySelector(".col"));
      const plan = [
        [cols[0], now(cols[0]), {x: -way * SHIFT, y: right - left, o: 0}, 0, 150],
        [cols[1], fresh ? {x: way * SHIFT, y: start - right, o: 0} : now(cols[1]), {x: 0, y: 0, o: 1}, 90, 260],
      ];
      // A page scrolled to its end stays there while its content is higher up.
      const tall = [out, into].map(el => el.scrollHeight);
      const panel = into.querySelector(".hero") || out.querySelector(".hero");
      const side = panel && panel.getBoundingClientRect().left - now(panel.closest(".col")).x;
      // White words show on the panel alone, never on the page below its foot.
      const cuts = [out, into].map(el => el.querySelector(".hero")).filter(Boolean).map(el => [el, foot(el)]);

      const play = (el, name, a, b, options) => {
        const last = (el.playing ||= {})[name];
        el.playing[name] = el.animate([{[name]: a}, {[name]: b}], {fill: "both", ...options});
        last?.cancel();
      };
      const move = ({x, y}) => `translate3d(${x}px,${y}px,0)`;
      [out, into].forEach((el, i) => el.style.setProperty("--tall", tall[i] + "px"));
      for (const [col, a, b, delay, duration] of plan) {
        play(col, "transform", move(a), move(b), {duration: MS, easing: ease});
        play(col, "opacity", a.o, b.o, {duration, delay, easing: "ease-out"});
        // The panel and whatever floats above the dock keep their height.
        for (const el of col.children) {
          if (!el.matches(".strip,.hero,.stick,.finder")) continue;
          const back = ({x, y}) => move({x: el.matches(".strip") ? -x : 0, y: -y});
          play(el, "transform", back(a), back(b), {duration: MS, easing: ease});
        }
      }
      const cut = y => `inset(0px -99px ${y}px -99px)`;
      for (const [el, bottom] of cuts) play(el, "clipPath", cut(bottom - start), cut(bottom - right), {duration: MS, easing: ease});
      if (panel && (start > 0 || right > 0)) {
        // Taller than it ever shows, so that moving it is all it takes.
        const height = Math.ceil(Math.max(start, right)) + 40;
        Object.assign(tide.style, {left: side + "px", width: panel.offsetWidth + "px", height: height + "px"});
        tide.classList.add("on");
        play(tide, "transform", `translate3d(0,${start - height}px,0)`, `translate3d(0,${right - height}px,0)`, {duration: MS, easing: ease});
      }
      // Tidy up once the last of it has landed, however slow the phone. A tap
      // halfway replaces this animation, and with it the end it would have had.
      cols[1].playing.transform.onfinish = () => {
        for (const el of document.querySelectorAll(".pane.sliding")) {
          const col = el.querySelector(".col");
          for (const part of [col, ...col.children, tide]) {
            for (const animation of Object.values(part.playing || {})) animation.cancel();
            part.playing = null;
          }
          el.classList.remove("sliding");
          el.style.removeProperty("--tall");
          el.removeAttribute("aria-hidden");
        }
        tide.classList.remove("on");
      };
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
    // The same for a meal estimated again: it keeps its place in the day, and
    // the page only moves if its question or problem is out of sight.
    showMeal(id) {
      requestAnimationFrame(() => requestAnimationFrame(() => {
        document.querySelector(`.ask[data-meal="${id}"]`)?.scrollIntoView({block: "nearest", behavior: reduced.matches ? "auto" : "smooth"});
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
