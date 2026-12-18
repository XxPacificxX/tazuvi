// Renders the README images in docs/readme/ from the website's home page.
// Needs Node and Playwright with Chromium. Run from the repository root:
//   node scripts/readme-images.js
const { chromium } = require("playwright");
const path = require("path");

const root = path.resolve(__dirname, "..");
const site = "file://" + path.join(root, "website", "index.html");
const out = path.join(root, "docs", "readme");
const bootShot = "file://" + path.join(root, "docs", "secure-core.png");

// Keep each panel's label and headline; the README carries the rest as text.
const textOnly = `footer { display: none !important; }
  .panel .txt p, .panel .txt .row, .panel .txt > .btn { display: none !important; }
  .panel .txt { padding-bottom: 64px !important; }`;
const noHeader = `.top { display: none !important; }`;
const logoOnly = `.top { position: absolute !important; } .top .nav, .top .menu, .top .btn { display: none !important; }`;
const jpg = { type: "jpeg", quality: 90 };

(async () => {
  const browser = await chromium.launch();
  const shoot = async (width, height, scale, css, jobs, prepare) => {
    const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: scale, reducedMotion: "reduce" });
    await page.goto(site, { waitUntil: "networkidle" });
    await page.addStyleTag({ content: css });
    if (prepare) await page.evaluate(prepare, bootShot);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(300);
    for (const [name, file, opts] of jobs) {
      await page.locator(`.panel[data-name="${name}"]`).screenshot({ path: path.join(out, file), ...opts });
    }
    await page.close();
  };

  await shoot(1200, 600, 2, textOnly + logoOnly, [["hero", "hero.jpg", jpg]]);
  await shoot(1200, 600, 2, textOnly + noHeader, [
    ["os", "os.jpg", jpg], ["phone", "phone.jpg", jpg], ["computers", "computers.jpg", jpg],
    ["business", "business.jpg", jpg], ["promise", "promise.jpg", jpg],
  ]);
  // The boot panel shows the latest boot screenshot instead of the first one.
  await shoot(1200, 600, 2, textOnly + noHeader +
    `.shot { height: auto !important; left: 66% !important; top: 46% !important; width: 600px !important; }`,
    [["boot", "boot.jpg", { type: "jpeg", quality: 92 }]],
    (src) => {
      const img = document.querySelector(".panel[data-name=boot] img.shot");
      img.removeAttribute("width"); img.removeAttribute("height"); img.src = src;
      return new Promise((done) => (img.complete ? done() : (img.onload = done)));
    });
  // Social preview for the repository page: 1280x640, as GitHub recommends.
  await shoot(1280, 640, 1, textOnly + logoOnly, [["hero", "social-preview.png", {}]]);
  await browser.close();
})();
