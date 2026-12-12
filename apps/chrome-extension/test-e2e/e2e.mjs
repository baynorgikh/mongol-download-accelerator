// Бодит Chrome + extension + native host + engine + local test server-тэй end-to-end тест.
//
//   cargo build --release -p mda-native-messaging -p mda-tests
//   pnpm --filter chrome-extension build
//   node apps/chrome-extension/test-e2e/e2e.mjs
//
// CHROME_PATH орчны хувьсагчаар Chrome-ийн замыг өгч болно.
import puppeteer from "puppeteer-core";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, copyFileSync, readdirSync, readFileSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "../../..");
const BIN = join(ROOT, "target/release");
const DIST = join(ROOT, "apps/chrome-extension/dist");
const EXT_ID = "dkapmkafafhnombedlcknebkdecjnhai";
const CHROME = process.env.CHROME_PATH ?? "/usr/bin/google-chrome";
const SIZE = 32 * 1024 * 1024;
const PORT = 18555;

const home = mkdtempSync(join(tmpdir(), "mda-e2e-"));
const env = { ...process.env, HOME: home, MDA_DATA_DIR: join(home, "data"), MDA_LOG: "info" };
const procs = [];
const log = (...a) => console.log("[e2e]", ...a);
let failed = false;
const check = (cond, msg) => { if (!cond) { failed = true; console.error("✗", msg); } else console.log("✓", msg); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function sha256File(p) { return createHash("sha256").update(readFileSync(p)).digest("hex"); }

async function waitFor(fn, timeout, what) {
  const t = Date.now();
  while (Date.now() - t < timeout) {
    try { const v = await fn(); if (v) return v; } catch {}
    await sleep(200);
  }
  throw new Error(`timeout: ${what}`);
}

async function launchChrome() {
  const profile = join(home, "profile");
  mkdirSync(join(profile, "NativeMessagingHosts"), { recursive: true });
  copyFileSync(join(home, "data/native-host/com.mongol.download_accelerator.json"),
    join(profile, "NativeMessagingHosts/com.mongol.download_accelerator.json"));
  return puppeteer.launch({
    executablePath: CHROME,
    headless: true,
    env,
    userDataDir: profile,
    args: [`--disable-extensions-except=${DIST}`, `--load-extension=${DIST}`, "--no-sandbox", "--no-first-run"],
    enableExtensions: [DIST],
  });
}

async function popupText(browser) {
  const page = await browser.newPage();
  await page.goto(`chrome-extension://${EXT_ID}/popup.html`);
  return page;
}

try {
  // 1. Test server
  const srv = spawn(join(BIN, "mda-test-server"), ["--size", String(SIZE), "--port", String(PORT), "--per-conn-bps", String(512 * 1024)], { env });
  procs.push(srv);
  const srvLine = await new Promise((res) => srv.stdout.on("data", (d) => res(String(d))));
  const expectedSha = /sha256=([0-9a-f]{64})/.exec(srvLine)[1];
  log("server:", srvLine.trim());

  // 2. Native host суулгах (manifest + allowed origin)
  log(execFileSync(join(BIN, "mda-native-host"), ["--install", EXT_ID, "--app", join(BIN, "mda-engine")], { env }).toString().trim());

  // 3. Engine (desktop app-ийн оронд headless)
  const engine = spawn(join(BIN, "mda-engine"), [], { env, stdio: "ignore" });
  procs.push(engine);
  await waitFor(() => existsSync(join(home, "data/ipc.json")), 10000, "engine ipc.json");

  // 4. Chrome + extension
  let browser = await launchChrome();
  let page = await popupText(browser);
  await waitFor(() => page.evaluate(() => document.body.innerText.includes("Програмтай холбогдсон")), 15000, "popup connected");
  check(true, "Popup: native host-оор engine-тэй холбогдсон (Монгол UI)");

  // 5. Шууд URL оруулж татах
  await page.type("input.mda-input", `http://127.0.0.1:${PORT}/f/e2e-file.bin`);
  await page.click("button.mda-btn--primary");
  await waitFor(() => page.evaluate(() => document.body.innerText.includes("Татаж байна")), 10000, "downloading shown");
  const txt = await page.evaluate(() => document.body.innerText);
  check(/холболт: \d+ \/ 8|Холболт: \d+ \/ 8/i.test(txt), "Popup: идэвхтэй холболт / 8 харагдаж байна");
  check(/MB\/s|KB\/s/.test(txt), "Popup: бодит хурд харагдаж байна");

  // 6. Browser хаагдана — таталт engine дээр үргэлжилнэ
  await browser.close();
  log("Chrome хаагдлаа");
  await sleep(1500);
  const dl = join(home, "Downloads");
  const partsDuring = existsSync(dl) ? readdirSync(dl).filter((f) => f.endsWith(".mda-part")) : [];
  check(partsDuring.length === 1, "Chrome хаагдсаны дараа таталт engine дээр үргэлжилж байна");

  // 7. Chrome дахин нээгдэнэ — одоо байгаа таталт харагдана
  browser = await launchChrome();
  page = await popupText(browser);
  await waitFor(() => page.evaluate(() => document.body.innerText.includes("e2e-file.bin")), 15000, "task visible after restart");
  check(true, "Chrome дахин нээгдэхэд ажиллаж буй таталт харагдлаа");
  await waitFor(() => page.evaluate(() => document.body.innerText.includes("Дууссан")), 60000, "completed");
  const file = join(dl, "e2e-file.bin");
  check(existsSync(file) && sha256File(file) === expectedSha, "Татсан файлын SHA-256 эх файлтай таарч байна");

  // 8. Dashboard
  const dash = await browser.newPage();
  await dash.goto(`chrome-extension://${EXT_ID}/dashboard.html`);
  await waitFor(() => dash.evaluate(() => document.body.innerText.includes("Хурдны түүх")), 5000, "dashboard");
  const dtxt = await dash.evaluate(() => document.body.innerText);
  check(["Нүүр хуудас", "Бүх таталт", "Татаж байна", "Дууссан", "Түр зогсоосон", "Алдаатай", "Таталтын дараалал", "Тохиргоо"].every((s) => dtxt.includes(s)),
    "Dashboard: 8 үндсэн цэс Монголоор");

  // 9. Chrome-ийн таталтыг барих ("Асууж байх" горим)
  const promptTarget = browser.waitForTarget((t) => t.url().includes("prompt.html"), { timeout: 15000 });
  const dlPage = await browser.newPage();
  await dlPage.goto(`http://127.0.0.1:${PORT}/f/intercepted.bin`).catch(() => {});
  const pt = await promptTarget;
  const pp = await pt.page();
  await waitFor(() => pp.evaluate(() => document.body.innerText.includes("хурдасгаж татах уу")), 5000, "prompt text");
  check(true, "Chrome-ийн таталт баригдаж, хэрэглэгчээс асуув");
  await pp.click("button.mda-btn--primary");
  await waitFor(() => page.evaluate(() => document.body.innerText.includes("intercepted.bin")), 15000, "intercepted added");
  check(true, "Зөвшөөрсний дараа таталт engine рүү шилжлээ");
  await waitFor(() => existsSync(join(dl, "intercepted.bin")), 60000, "intercepted completed");
  check(sha256File(join(dl, "intercepted.bin")) === expectedSha, "Баригдсан таталтын SHA-256 таарсан");

  await browser.close();
} catch (e) {
  failed = true;
  console.error("✗ E2E алдаа:", e.message);
  try { console.error(readFileSync(join(home, "data/logs/native-host.log"), "utf8").slice(-2000)); } catch {}
} finally {
  for (const p of procs) p.kill("SIGINT");
}
await sleep(500);
process.exit(failed ? 1 : 0);
