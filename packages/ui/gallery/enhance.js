/* Gallery behaviour: the components are server-rendered, this adds what a browser app would do with
   state. Theme switch, tabs, tooltips, dialogs, copy, table selection and sorting. */
(function () {
  var doc = document;
  var root = doc.documentElement;

  /* Theme: ?theme=paper, else the stored choice, else dark. */
  var THEMES = ["ink", "paper", "vault"];
  function setTheme(t, persist) {
    if (THEMES.indexOf(t) < 0) t = "ink";
    root.setAttribute("data-theme", t);
    doc.querySelectorAll('input[name="gallery-theme"]').forEach(function (r) { r.checked = r.value === t; });
    if (persist) try { localStorage.setItem("swn-gallery-theme", t); } catch (e) {}
  }
  var q = new URLSearchParams(location.search).get("theme");
  var stored = null;
  try { stored = localStorage.getItem("swn-gallery-theme"); } catch (e) {}
  setTheme(q || stored || "ink", false);
  doc.querySelectorAll('input[name="gallery-theme"]').forEach(function (r) {
    r.addEventListener("change", function () { if (r.checked) setTheme(r.value, true); });
  });

  /* Tabs: automatic activation, arrows, Home, End. */
  doc.querySelectorAll("[data-swn-tabs]").forEach(function (box) {
    var tabs = Array.prototype.slice.call(box.querySelectorAll('[role="tab"]'));
    function select(tab, focus) {
      tabs.forEach(function (t) {
        var on = t === tab;
        t.setAttribute("aria-selected", on ? "true" : "false");
        t.tabIndex = on ? 0 : -1;
        var p = doc.getElementById(t.getAttribute("aria-controls"));
        if (p) p.hidden = !on;
      });
      if (focus) tab.focus();
    }
    tabs.forEach(function (t) { t.addEventListener("click", function () { select(t, false); }); });
    box.querySelector('[role="tablist"]').addEventListener("keydown", function (e) {
      var on = tabs.filter(function (t) { return !t.disabled; });
      var i = on.indexOf(doc.activeElement);
      if (i < 0) return;
      var n = e.key === "ArrowRight" ? (i + 1) % on.length : e.key === "ArrowLeft" ? (i - 1 + on.length) % on.length : e.key === "Home" ? 0 : e.key === "End" ? on.length - 1 : -1;
      if (n < 0) return;
      e.preventDefault();
      select(on[n], true);
    });
  });

  /* Tooltips: Escape dismisses, leaving re-arms. */
  doc.addEventListener("keydown", function (e) {
    if (e.key === "Escape") doc.querySelectorAll(".swn-tip").forEach(function (t) { t.setAttribute("data-dismissed", ""); });
  });
  doc.querySelectorAll(".swn-tip").forEach(function (t) {
    function rearm() { t.removeAttribute("data-dismissed"); }
    t.addEventListener("mouseleave", rearm);
    t.addEventListener("focusout", rearm);
  });

  /* Dialogs: showModal() gives the focus trap, inert page and Escape for free. */
  doc.querySelectorAll("[data-swn-open]").forEach(function (b) {
    b.addEventListener("click", function () {
      var d = doc.getElementById(b.getAttribute("data-swn-open"));
      if (d && !d.open) d.showModal();
    });
  });
  doc.querySelectorAll("dialog.swn-dialog:not(.swn-dialog--inline)").forEach(function (d) {
    d.addEventListener("click", function (e) { if (e.target === d) d.close(); });
    d.querySelectorAll("[data-swn-close]").forEach(function (b) { b.addEventListener("click", function () { d.close(); }); });
  });

  /* Copy: confirmation as text, icon and live region. */
  doc.querySelectorAll(".swn-hash__copy").forEach(function (b) {
    var timer;
    b.addEventListener("click", function () {
      var wrap = b.closest(".swn-hash");
      var status = wrap.querySelector(".swn-hash__status");
      var texts = status.querySelectorAll("span");
      var subject = (b.getAttribute("aria-label") || "").replace(/^Copy /, "").replace(/ \S+$/, "");
      subject = subject.charAt(0).toUpperCase() + subject.slice(1);
      function show(state) {
        wrap.setAttribute("data-copy-state", state);
        status.setAttribute("data-state", state);
        texts[0].textContent = state === "idle" ? "" : state === "copied" ? "Copied" : "Copy failed";
        texts[1].textContent = state === "copied" ? subject + " copied to clipboard" : state === "failed" ? "Could not copy the " + subject.toLowerCase() + ". Select it and copy it manually" : "";
        b.querySelector("svg").innerHTML = state === "copied" ? '<path d="m5 12.5 4.5 4.5L19 7.5"/>' : '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3"/>';
      }
      var value = b.getAttribute("data-copy-value");
      var done = function (ok) { show(ok ? "copied" : "failed"); clearTimeout(timer); timer = setTimeout(function () { show("idle"); }, 1800); };
      if (navigator.clipboard) navigator.clipboard.writeText(value).then(function () { done(true); }, function () { done(false); });
      else done(false);
    });
  });

  /* Toggle chips, dismissible banners and toasts. */
  doc.querySelectorAll(".swn-chip__main").forEach(function (b) {
    b.addEventListener("click", function () {
      var on = b.getAttribute("aria-pressed") !== "true";
      b.setAttribute("aria-pressed", String(on));
      var chip = b.closest(".swn-chip");
      if (on) chip.setAttribute("data-selected", ""); else chip.removeAttribute("data-selected");
    });
  });
  doc.querySelectorAll(".swn-chip__remove").forEach(function (b) {
    b.addEventListener("click", function () { var c = b.closest(".swn-chip"); c.hidden = true; });
  });
  doc.querySelectorAll('.swn-banner [aria-label="Dismiss message"], .swn-toast [aria-label="Dismiss notification"]').forEach(function (b) {
    b.addEventListener("click", function () { b.closest(".swn-banner, .swn-toast").hidden = true; });
  });

  /* Tables: roving row focus, selection, sorting from data-sort-value. */
  doc.querySelectorAll(".swn-table").forEach(function (table) {
    var body = table.querySelector("tbody");
    var rows = function () { return Array.prototype.slice.call(body.querySelectorAll("tr[data-row]")); };
    function select(tr) {
      rows().forEach(function (r) { var on = r === tr; r.setAttribute("aria-selected", String(on)); if (on) r.setAttribute("data-selected", ""); else r.removeAttribute("data-selected"); });
    }
    function rove(tr) { rows().forEach(function (r) { r.tabIndex = r === tr ? 0 : -1; }); }
    body.addEventListener("focusin", function (e) { var tr = e.target.closest && e.target.closest("tr[data-row]"); if (tr && tr.hasAttribute("tabindex")) rove(tr); });
    body.addEventListener("click", function (e) { var tr = e.target.closest("tr[data-row]"); if (tr && tr.hasAttribute("aria-selected")) select(tr); });
    body.addEventListener("keydown", function (e) {
      var tr = e.target.closest && e.target.closest("tr[data-row]");
      if (!tr || !tr.hasAttribute("aria-selected")) return;
      var all = rows(), i = all.indexOf(tr);
      if ((e.key === "Enter" || e.key === " ") && e.target === tr) { e.preventDefault(); select(tr); return; }
      var n = e.key === "ArrowDown" ? i + 1 : e.key === "ArrowUp" ? i - 1 : e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : -1;
      if (n >= 0 && all[n]) { e.preventDefault(); all[n].focus(); }
    });
    var original = rows();
    table.querySelectorAll(".swn-th-sort").forEach(function (btn) {
      btn.addEventListener("click", function () {
        var th = btn.closest("th");
        var cols = Array.prototype.slice.call(th.parentNode.children);
        var idx = cols.indexOf(th);
        var cur = th.getAttribute("aria-sort");
        var next = cur === "ascending" ? "descending" : cur === "descending" ? "none" : "ascending";
        cols.forEach(function (c) { if (c.hasAttribute("aria-sort")) c.setAttribute("aria-sort", "none"); });
        th.setAttribute("aria-sort", next);
        var list = original.slice();
        if (next !== "none") {
          var sign = next === "ascending" ? 1 : -1;
          list = list.map(function (r, i) { return { r: r, i: i, v: r.children[idx].getAttribute("data-sort-value") }; }).sort(function (a, b) {
            if (a.v === null || b.v === null) return a.v === b.v ? a.i - b.i : a.v === null ? 1 : -1;
            var x = Number(a.v), y = Number(b.v);
            var c = isNaN(x) || isNaN(y) ? a.v.localeCompare(b.v, "en", { numeric: true, sensitivity: "base" }) : x - y;
            return sign * c || a.i - b.i;
          }).map(function (o) { return o.r; });
        }
        list.forEach(function (r) { body.appendChild(r); });
        table.querySelectorAll("th .swn-th-sort svg").forEach(function (svg) {
          var own = svg.closest("th");
          var state = own.getAttribute("aria-sort");
          svg.innerHTML = state === "ascending" ? '<path d="M12 19.5v-15m-6 6 6-6 6 6"/>' : state === "descending" ? '<path d="M12 4.5v15m-6-6 6 6 6-6"/>' : '<path d="M8 4v16m-3.5-3.5L8 20l3.5-3.5M16 20V4m-3.5 3.5L16 4l3.5 3.5"/>';
        });
      });
    });
  });
})();
