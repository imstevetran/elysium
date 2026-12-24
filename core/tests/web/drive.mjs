// node drive.mjs CHROME URL PROFILE_DIR
// Opens URL in headless Chrome and waits (real time, up to 30 s) until the
// page's title is PASS or FAIL; prints the title. Uses the DevTools
// protocol over a WebSocket, so a page that compiles wasm in the background
// is waited for (a --virtual-time-budget can run out first).
import { spawn } from "node:child_process";
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";

const [chrome, url, profile] = process.argv.slice(2);
const proc = spawn(chrome, [
  "--headless=new", "--disable-gpu", "--no-first-run", "--no-sandbox", "--remote-debugging-port=0",
  `--user-data-dir=${profile}`, "about:blank",
], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const deadline = Date.now() + 30000;
let result = "(no page)";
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
  });
  const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  await send("Page.navigate", { url });
  while (Date.now() < deadline) {
    const r = await send("Runtime.evaluate", { expression: "document.readyState === 'complete' ? document.title : 'running'" });
    const title = r && r.result && r.result.value;
    // An app may set its own title (a game does): wait for the verdict.
    if (title && (title === "PASS" || title.startsWith("FAIL"))) { result = title; break; }
    await sleep(100);
  }
  ws.close();
} catch (e) {
  result = "driver error: " + e.message;
} finally {
  proc.kill();
}
console.log(result);
process.exit(0);
