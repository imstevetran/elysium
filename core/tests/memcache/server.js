// A small memcached (its text protocol) for the memcache tests, so they
// don't need memcached installed. It listens on a free port and prints it.
const net = require("net");
const items = new Map();
const now = () => Date.now() / 1000;
const live = (k) => { const e = items.get(k); if (!e) return null; if (e.exp && e.exp <= now()) { items.delete(k); return null; } return e; };
const exp = (s) => { const n = Number(s); return n === 0 ? 0 : now() + n; };
const server = net.createServer((sock) => {
  let buf = Buffer.alloc(0);
  sock.on("data", (d) => {
    buf = Buffer.concat([buf, d]);
    for (;;) {
      const end = buf.indexOf("\r\n");
      if (end < 0) return;
      const parts = buf.subarray(0, end).toString().split(" ");
      const [cmd, key] = parts;
      if (["set", "add", "replace", "append", "prepend"].includes(cmd)) {
        const n = Number(parts[4]);
        if (buf.length < end + 2 + n + 2) return;
        const data = buf.subarray(end + 2, end + 2 + n);
        buf = buf.subarray(end + 2 + n + 2);
        const e = live(key);
        let ok = true;
        if (cmd === "add" && e) ok = false;
        if ((cmd === "replace" || cmd === "append" || cmd === "prepend") && !e) ok = false;
        if (ok) {
          if (cmd === "append") e.data = Buffer.concat([e.data, data]);
          else if (cmd === "prepend") e.data = Buffer.concat([data, e.data]);
          else items.set(key, { data: Buffer.from(data), exp: exp(parts[3]) });
        }
        sock.write(ok ? "STORED\r\n" : "NOT_STORED\r\n");
        continue;
      }
      buf = buf.subarray(end + 2);
      if (cmd === "get") {
        for (const k of parts.slice(1)) {
          const e = live(k);
          if (e) sock.write(Buffer.concat([Buffer.from("VALUE " + k + " 0 " + e.data.length + "\r\n"), e.data, Buffer.from("\r\n")]));
        }
        sock.write("END\r\n");
      } else if (cmd === "delete") {
        sock.write(live(key) && items.delete(key) ? "DELETED\r\n" : "NOT_FOUND\r\n");
      } else if (cmd === "incr" || cmd === "decr") {
        const e = live(key);
        if (!e) { sock.write("NOT_FOUND\r\n"); continue; }
        const v = Math.max(0, Number(e.data.toString()) + (cmd === "incr" ? 1 : -1) * Number(parts[2]));
        e.data = Buffer.from(String(v));
        sock.write(v + "\r\n");
      } else if (cmd === "touch") {
        const e = live(key);
        if (e) e.exp = exp(parts[2]);
        sock.write(e ? "TOUCHED\r\n" : "NOT_FOUND\r\n");
      } else if (cmd === "flush_all") {
        items.clear();
        sock.write("OK\r\n");
      } else if (cmd === "version") {
        sock.write("VERSION 1.6.0-test\r\n");
      } else {
        sock.write("ERROR\r\n");
      }
    }
  });
  sock.on("error", () => {});
});
server.listen(0, "127.0.0.1", () => console.log(server.address().port));
