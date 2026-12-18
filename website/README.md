# Tazuvi website

The public website for Tazuvi: a static site with no build step and no
tracking. Open `index.html` in a browser to view it.

| Page | What it covers |
| --- | --- |
| `index.html` | Home: the promise, products, what boots today, business, roadmap |
| `os.html` | Tazuvi OS: architecture, grants demo, designed features, comparison |
| `devices.html` | Concept hardware: Tazuvi Phone, Book and Station |
| `business.html` | Tazuvi for business: console, use cases, plans, early access form |
| `security.html` | Trust promise, honest threat model, reporting security issues |
| `roadmap.html` | The step-by-step plan |
| `developers.html` | Build from source and contribute |
| `brand.html` | Brand guidelines: logo, colours, type, voice |

Shared header, footer and styles live in `assets/site.js` and
`assets/site.css`. The only outside requests are Google Fonts; the site falls
back to system fonts without them.

The early access form does not send anything yet: it needs a backend (or a
privacy-respecting form service) before launch.

## Publishing

`.github/workflows/pages.yml` deploys this folder to GitHub Pages on every push
to `main` that touches `website/`. Turn it on once under the repository's
Settings, Pages, Source: GitHub Actions.
