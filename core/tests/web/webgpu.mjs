// node webgpu.mjs CHROME URL PROFILE_DIR POINTS
// Opens URL in headless Chrome with WebGPU on, waits until the page's
// canvas has been there for 2 s, then prints JSON: whether the browser has
// a WebGPU adapter, the console's errors, and the colour at each of POINTS
// ([[x, y], ...] in canvas pixels), read from screenshots: a WebGPU
// canvas can't be read back from the page between frames.
import { spawn } from "node:child_process";
import { readFileSync, existsSync } from "node:fs";
import { inflateSync } from "node:zlib";
import { join } from "node:path";

const [chrome, url, profile, pointsText] = process.argv.slice(2);
const points = JSON.parse(pointsText);
const proc = spawn(chrome, [
  "--headless=new", "--enable-unsafe-webgpu", "--enable-unsafe-swiftshader", "--use-webgpu-adapter=swiftshader",
  "--no-first-run", "--no-sandbox", "--remote-debugging-port=0", "--window-size=400,300", "--force-device-scale-factor=1",
  `--user-data-dir=${profile}`, "about:blank",
], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const deadline = Date.now() + 60000;
const result = { adapter: false, errors: [], pixels: [] };

// One pixel's colour from a 1 x 1 PNG (any row filter leaves a lone pixel as it is).
function pixel(png) {
  let i = 8, idat = [];
  while (i < png.length) {
    const n = png.readUInt32BE(i), kind = png.toString("ascii", i + 4, i + 8);
    if (kind === "IDAT") idat.push(png.subarray(i + 8, i + 8 + n));
    i += 12 + n;
  }
  const raw = inflateSync(Buffer.concat(idat));
  return [raw[1], raw[2], raw[3]];
}

try {
  const portFile = join(profile, "DevToolsActivePort");
  while (!existsSync(portFile) && Date.now() < deadline) await sleep(100);
  const port = readFileSync(portFile, "utf8").split("\n")[0];
  let target;
  while (!target && Date.now() < deadline) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      target = list.find((t) => t.type === "page");
    } catch { await sleep(100); }
  }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r, { once: true }));
  let id = 0;
  const waiting = new Map();
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    if (waiting.has(m.id)) { waiting.get(m.id)(m.result); waiting.delete(m.id); }
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") {
      result.errors.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
    }
    if (m.method === "Runtime.exceptionThrown") result.errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
  });
  const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const evaluate = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }))?.result?.value;
  await send("Runtime.enable");
  await send("Page.navigate", { url });
  while (Date.now() < deadline) {
    const ready = await evaluate("document.readyState === 'complete' && !!document.querySelector('canvas')");
    if (ready) break;
    await sleep(100);
  }
  result.adapter = !!(await evaluate("navigator.gpu ? navigator.gpu.requestAdapter().then((a) => !!a) : false"));
  await sleep(2000);
  const box = await evaluate("(() => { const r = document.querySelector('canvas').getBoundingClientRect(); return [r.left, r.top]; })()");
  for (const [x, y] of points) {
    const shot = await send("Page.captureScreenshot", { format: "png", clip: { x: box[0] + x, y: box[1] + y, width: 1, height: 1, scale: 1 } });
    result.pixels.push(pixel(Buffer.from(shot.data, "base64")));
  }
  ws.close();
} catch (e) {
  result.errors.push("driver error: " + e.message);
} finally {
  proc.kill();
}
console.log(JSON.stringify(result));
process.exit(0);
