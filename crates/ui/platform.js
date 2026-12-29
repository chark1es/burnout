// Small WebView adapter. Rust owns all workout state and decisions.
(() => {
  const native = "__TAURI_INTERNALS__" in window || "__TAURI__" in window ||
    !/^https?:$/.test(location.protocol) || /^(tauri|asset)\.localhost$/.test(location.hostname);
  const demo = native ? null : new URLSearchParams(location.search).get("demo");
  const key = demo === "1" || demo === "empty" ? "burnout.preview." + demo : "burnout";
  let audio;
  const queues = {save:Promise.resolve(), timer:Promise.resolve()};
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
  window.BurnoutPlatform = {
    native: () => native,
    demo: () => demo || "",
    id: () => {
      const bytes = crypto.getRandomValues(new Uint8Array(16));
      return Array.from(bytes, n => n.toString(16).padStart(2, "0")).join("");
    },
    async invoke(command, args) {
      const run = () => window.__TAURI__.core.invoke(command, JSON.parse(args));
      const ordered = /^(save_state|save_restore_point|load_restore_point|plugin:burnout\|timer_)/.test(command);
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
        case "plugin:burnout|pick_file": return JSON.stringify(await pick());
        case "plugin:burnout|share_file": {
          const url = URL.createObjectURL(new Blob([data.contents], {type:"application/json"}));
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
    focusScreen() {
      requestAnimationFrame(() => {
        const sheet = document.querySelector(".sheet");
        const main = sheet || document.querySelector("main");
        main?.focus({preventScroll:true});
        if (!sheet) window.scrollTo(0,0);
        const graph = document.querySelector(".weeks");
        if (graph) graph.scrollLeft = graph.scrollWidth;
      });
    }
  };
})();
