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
  const repo = "https://github.com/XxPacificxX/tazuvi";
  const here = location.pathname.split("/").pop() || "index.html";
  const mark = (id) => `<svg viewBox="-50 -24 436 112" aria-hidden="true"><defs><radialGradient id="${id}" cx=".34" cy=".3" r=".85"><stop offset="0" stop-color="#f1f4f7"/><stop offset=".45" stop-color="#9aa4b1"/><stop offset="1" stop-color="#2a3038"/></radialGradient></defs><g transform="rotate(-2 166 44)"><path d="M-40 44A206 28 0 0 1 372 44" fill="none" stroke="#b8c4d0" stroke-width="2.5" opacity=".55"/></g><g fill="none" stroke="#e8eaed" stroke-width="8" stroke-linejoin="miter" stroke-miterlimit="10"><path d="M0 4H50M25 4V60"/><path d="M64 60 91 4 118 60"/><path d="M132 4H178L132 56H178"/><path d="M196 0V34A26 26 0 0 0 248 34V0"/><path d="M262 4 289 60 316 4"/><path d="M332 0V60"/></g><g transform="rotate(-2 166 44)"><path d="M-40 44A206 28 0 0 0 372 44" fill="none" stroke="#050608" stroke-width="9"/><path d="M-40 44A206 28 0 0 0 372 44" fill="none" stroke="#e8eaed" stroke-width="3"/><circle cx="372" cy="44" r="14" fill="#050608"/><circle cx="372" cy="44" r="11" fill="url(#${id})"/></g></svg>`;

  const top = document.createElement("header");
  top.className = "top";
  top.innerHTML = `
    <a class="logo" href="index.html" aria-label="Tazuvi home">${mark("tz-a")}</a>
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
    ["Company", [["business.html", "For business"], ["security.html", "Our promise"], ["roadmap.html", "Roadmap"], ["brand.html", "Brand"], ["business.html#contact", "Contact"]]],
    ["Open source", [[repo, "Source code"], ["developers.html", "Build it yourself"], ["security.html#report", "Report a security issue"], [repo + "/blob/main/docs/ROADMAP.md", "Technical roadmap"]]],
  ];
  const foot = document.createElement("footer");
  foot.className = "foot";
  foot.innerHTML = `
    <div class="cols">
      <div>
        <a class="logo" href="index.html" aria-label="Tazuvi home">${mark("tz-b")}</a>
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
    const n = +g.dataset.n || 140, w = +g.dataset.w || 1600, h = +g.dataset.h || 700, x0 = +g.dataset.x || 0;
    let seed = +g.dataset.seed || 7;
    const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    let out = "";
    for (let i = 0; i < n; i++) {
      const r = rnd() < 0.08 ? 1.6 : 0.5 + rnd() * 0.8;
      const cls = rnd() < 0.15 ? ' class="twinkle" style="animation-delay:' + (rnd() * 4).toFixed(2) + 's"' : "";
      out += `<circle cx="${(x0 + rnd() * w).toFixed(1)}" cy="${(rnd() * h).toFixed(1)}" r="${r.toFixed(2)}" fill="#fff" opacity="${(0.3 + rnd() * 0.7).toFixed(2)}"${cls}/>`;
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
