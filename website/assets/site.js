// Tazuvi website: shared header, footer and small interactions.
{
  const pages = [
    ["os.html", "Tazuvi OS"],
    ["devices.html", "Devices"],
    ["business.html", "Business"],
    ["security.html", "Trust"],
    ["roadmap.html", "Roadmap"],
    ["developers.html", "Developers"],
  ];
  const repo = "https://github.com/xxpacificxx/elara";
  const here = location.pathname.split("/").pop() || "index.html";
  const mark = `<svg viewBox="0 0 32 32" aria-hidden="true"><path d="M16 2 4 7v8c0 7.4 5 13.2 12 15 7-1.8 12-7.6 12-15V7L16 2Z" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linejoin="round"/><path d="M10 11h12M16 11v12" stroke="#ff5a36" stroke-width="2.6" stroke-linecap="round"/></svg>`;

  const top = document.createElement("header");
  top.className = "top";
  top.innerHTML = `
    <a class="logo" href="index.html" aria-label="Tazuvi home">${mark}TAZUVI</a>
    <button class="menu" id="menu" aria-expanded="false" aria-controls="nav" aria-label="Open menu">☰</button>
    <nav class="nav" id="nav">${pages.map(([href, name]) =>
      `<a href="${href}"${href === here ? ' aria-current="page"' : ""}>${name}</a>`).join("")}</nav>
    <a class="btn sm" href="business.html#contact">Get early access</a>`;
  document.body.prepend(top);

  const menu = document.getElementById("menu");
  const nav = document.getElementById("nav");
  menu.addEventListener("click", () => {
    const open = nav.classList.toggle("open");
    menu.setAttribute("aria-expanded", open);
    menu.textContent = open ? "✕" : "☰";
  });

  const cols = [
    ["Products", [["os.html", "Tazuvi OS"], ["devices.html#phone", "Tazuvi Phone"], ["devices.html#book", "Tazuvi Book"], ["devices.html#station", "Tazuvi Station"]]],
    ["Company", [["business.html", "For business"], ["security.html", "Our promise"], ["roadmap.html", "Roadmap"], ["business.html#contact", "Contact"]]],
    ["Open source", [[repo, "Source code"], ["developers.html", "Build it yourself"], ["security.html#report", "Report a security issue"], [repo + "/blob/main/docs/ROADMAP.md", "Technical roadmap"]]],
  ];
  const foot = document.createElement("footer");
  foot.className = "foot";
  foot.innerHTML = `
    <div class="cols">
      <div>
        <a class="logo" href="index.html">${mark}TAZUVI</a>
        <p class="dim" style="margin-top:16px;max-width:26em">Open source computers, phones and an operating system that answer to the people who own them. Your data is never sold.</p>
      </div>
      ${cols.map(([h, links]) => `<div><h4>${h}</h4>${links.map(([href, t]) => `<a href="${href}">${t}</a>`).join("")}</div>`).join("")}
    </div>
    <div class="base">
      <span>Tazuvi is free software, licensed MIT or Apache 2.0.</span>
      <span>Devices shown are concepts in development.</span>
    </div>`;
  document.body.append(foot);

  // Star field for any <g class="stars"> in an SVG.
  for (const g of document.querySelectorAll("g.stars")) {
    const n = +g.dataset.n || 140, w = +g.dataset.w || 1600, h = +g.dataset.h || 700;
    let seed = +g.dataset.seed || 7;
    const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    let out = "";
    for (let i = 0; i < n; i++) {
      const r = rnd() < 0.08 ? 1.6 : 0.5 + rnd() * 0.8;
      const cls = rnd() < 0.15 ? ' class="twinkle" style="animation-delay:' + (rnd() * 4).toFixed(2) + 's"' : "";
      out += `<circle cx="${(rnd() * w).toFixed(1)}" cy="${(rnd() * h).toFixed(1)}" r="${r.toFixed(2)}" fill="#fff" opacity="${(0.3 + rnd() * 0.7).toFixed(2)}"${cls}/>`;
    }
    g.innerHTML = out;
  }

  // Label table cells for the stacked phone layout.
  const label = () => {
    for (const c of document.querySelectorAll(".stack td:not([data-l])")) {
      let i = 0, p = c;
      while ((p = p.previousElementSibling)) i += p.colSpan;
      c.dataset.l = c.closest("table").rows[0].cells[i]?.textContent || "";
    }
  };
  const labeller = new MutationObserver(label);
  labeller.observe(document.body, { childList: true, subtree: true });

  // Forms have no server yet: confirm on the page and say so honestly.
  for (const f of document.querySelectorAll("form[data-local]")) {
    f.addEventListener("submit", e => {
      e.preventDefault();
      const msg = f.querySelector(".done-msg");
      if (msg) msg.style.display = "block";
      f.reset();
    });
  }
}
