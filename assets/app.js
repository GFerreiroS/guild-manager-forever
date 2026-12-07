// Raid Manager: lo poco que no hace htmx. Sin eval ni scripts en línea (CSP estricta).
(function () {
  "use strict";

  // Escritura en segundo plano con las mismas rutas que los formularios. Con la cabecera
  // HX-Request, los errores vuelven como fragmento para la zona de avisos (#flash).
  function post(url, values) {
    var body = new URLSearchParams(values || {});
    return fetch(url, {
      method: "POST",
      credentials: "same-origin",
      headers: { "HX-Request": "true", "Content-Type": "application/x-www-form-urlencoded" },
      body: body
    }).then(function (r) {
      if (r.headers.get("HX-Retarget")) {
        return r.text().then(function (html) {
          var flash = document.getElementById("flash");
          if (flash) { flash.innerHTML = html; }
        });
      }
    }).catch(function () {
      var flash = document.getElementById("flash");
      if (flash) { flash.textContent = flash.getAttribute("data-offline") || "⚠"; }
    }).finally(function () {
      document.body.dispatchEvent(new CustomEvent("refresh-live", { bubbles: true }));
    });
  }

  // Convocatoria: arrastrar entre columnas (tanque, sanador, dps y candidatos).
  function initLineup(root) {
    if (typeof Sortable === "undefined") { return; }
    var zones = root.querySelectorAll(".dropzone:not([data-locked])");
    zones.forEach(function (zone) {
      if (zone._sortable) { return; }
      var section = zone.closest("[data-event]");
      if (!section) { return; }
      var eventId = section.getAttribute("data-event");
      zone._sortable = Sortable.create(zone, {
        group: "lineup-" + eventId,
        animation: 120,
        filter: "form, button, select, input",
        preventOnFilter: false,
        onEnd: function (ev) {
          var cid = ev.item.getAttribute("data-character-id");
          var from = ev.from.getAttribute("data-role");
          var to = ev.to.getAttribute("data-role");
          if (!cid || from === to) { return; }
          var base = "/events/" + eventId + "/lineup";
          if (to === "") {
            post(base + "/" + cid + "/remove");
          } else if (from === "") {
            post(base, { character_id: cid, role: to });
          } else {
            post(base + "/" + cid + "/role", { role: to });
          }
        }
      });
    });
  }

  // Cerrar avisos al pulsarlos.
  document.addEventListener("click", function (ev) {
    var t = ev.target;
    if (t instanceof Element && t.closest("#flash .flash")) { t.closest(".flash").remove(); }
  });

  // Cambiar de idioma o de zona en un <select data-autosubmit> envía su formulario.
  document.addEventListener("change", function (ev) {
    var t = ev.target;
    if (t instanceof HTMLSelectElement && t.hasAttribute("data-autosubmit") && t.form) { t.form.requestSubmit(); }
  });

  // Tiempo real (D-13). Un único EventSource por pestaña: el servidor avisa de que algo que
  // muestra esta página cambió y la página se vuelve a pedir (con la sesión, así que los permisos
  // se comprueban como siempre) y se cambia el <main> sin recargar. Si el usuario está escribiendo,
  // arrastrando o esperando una respuesta, se espera; mientras, las zonas [data-live-part] que no
  // está tocando sí se refrescan.
  var live = { es: null, path: null, timer: 0, stale: false, busy: false };

  function editing(el) {
    return el instanceof Element && el.closest("main") !== null &&
      el.matches("input, textarea, select, [contenteditable]") &&
      !(el instanceof HTMLInputElement && (el.type === "submit" || el.type === "button" || el.type === "hidden"));
  }

  // Lo que impide cambiar el <main> ahora mismo; null si nada.
  function blocker() {
    if (document.hidden) { return document.body; }
    var busy = document.querySelector(".sortable-chosen, .sortable-drag, .htmx-request");
    if (busy) { return busy; }
    if (editing(document.activeElement)) { return document.activeElement; }
    return document.querySelector("main [data-dirty]");
  }

  function keepDetails(oldMain, newMain) {
    var open = {};
    oldMain.querySelectorAll("details[open] > summary").forEach(function (s) { open[s.textContent.trim()] = true; });
    newMain.querySelectorAll("details > summary").forEach(function (s) {
      if (open[s.textContent.trim()]) { s.parentElement.setAttribute("open", ""); }
    });
  }

  function swapPage(html) {
    var doc = new DOMParser().parseFromString(html, "text/html");
    var oldMain = document.querySelector("main[data-live]");
    var newMain = doc.querySelector("main[data-live]");
    if (!oldMain || !newMain) { return; }
    var y = window.scrollY;
    keepDetails(oldMain, newMain);
    oldMain.replaceWith(newMain);
    var oldHead = document.querySelector("header.top");
    var newHead = doc.querySelector("header.top");
    if (oldHead && newHead) { oldHead.replaceWith(newHead); }
    if (doc.title) { document.title = doc.title; }
    if (typeof htmx !== "undefined") { htmx.process(newMain); }
    initLineup(newMain);
    window.scrollTo(0, y);
  }

  function refresh() {
    live.timer = 0;
    if (!live.stale || live.busy) { return; }
    var b = blocker();
    if (b) {
      var main = document.querySelector("main[data-live]");
      if (b !== document.body && main && main.contains(b) && !b.closest("[data-live-part]") &&
          !document.querySelector(".htmx-request") && main.querySelector("[data-live-part]")) {
        document.body.dispatchEvent(new CustomEvent("refresh-live", { bubbles: true }));
      }
      live.timer = window.setTimeout(refresh, 1500);
      return;
    }
    live.stale = false;
    live.busy = true;
    var path = location.pathname;
    fetch(location.href, { credentials: "same-origin" }).then(function (r) {
      if (r.redirected && new URL(r.url).pathname !== path) { location.assign(r.url); return; }
      if (!r.ok) { return; }
      return r.text().then(function (html) {
        if (location.pathname !== path) { return; }
        if (blocker()) { live.stale = true; return; }
        swapPage(html);
      });
    }).catch(function () {
      live.stale = true;
    }).finally(function () {
      live.busy = false;
      if (live.stale && !live.timer) { live.timer = window.setTimeout(refresh, 1500); }
    });
  }

  function changed() {
    live.stale = true;
    if (!live.timer) { live.timer = window.setTimeout(refresh, 150); }
  }

  function connect() {
    var path = document.querySelector("main[data-live]") ? location.pathname : null;
    if (path === live.path && live.es) { return; }
    if (live.es) { live.es.close(); live.es = null; }
    live.path = path;
    live.stale = false;
    if (!path || typeof EventSource === "undefined") { return; }
    var es = new EventSource("/live?path=" + encodeURIComponent(path));
    var opened = false;
    es.addEventListener("change", changed);
    // Al reconectar (servidor reiniciado, red caída) se pudieron perder avisos.
    es.onopen = function () { if (opened) { changed(); } opened = true; };
    live.es = es;
  }

  // Formularios con cambios sin guardar: no se pisan.
  function markDirty(ev) {
    var t = ev.target;
    if (!(t instanceof Element) || !editing(t) || t.hasAttribute("data-autosubmit")) { return; }
    (t.form || t).setAttribute("data-dirty", "");
  }
  document.addEventListener("input", markDirty);
  document.addEventListener("change", markDirty);
  document.addEventListener("submit", function (ev) {
    if (ev.target instanceof HTMLFormElement) { ev.target.removeAttribute("data-dirty"); }
  });
  document.addEventListener("visibilitychange", function () {
    if (!document.hidden && live.stale && !live.timer) { live.timer = window.setTimeout(refresh, 50); }
  });

  document.addEventListener("htmx:load", function (ev) { initLineup(ev.detail.elt); });
  document.addEventListener("htmx:afterSettle", connect);
  document.addEventListener("htmx:historyRestore", connect);
  window.addEventListener("popstate", function () { window.setTimeout(connect, 0); });
  window.addEventListener("pagehide", function () { if (live.es) { live.es.close(); live.es = null; live.path = null; } });
  document.addEventListener("DOMContentLoaded", function () { initLineup(document); connect(); });
})();
