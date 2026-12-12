// Node controls for the defined example workloads.
import { readFileSync } from "node:fs";
import { basename } from "node:path";

function laps(file) {
    const lines = readFileSync(file, "utf8").replace(/\r\n/g, "\n").replace(/\n$/, "").split("\n");
    if (lines.length < 2 || lines[0] !== "car,lap,ms") throw Error("header");
    const cars = new Map();
    for (let i = 1; i < lines.length; i++) {
        const fields = lines[i].split(",");
        const [name, lap, ms] = fields, n = Number(lap), t = Number(ms);
        const [last, count, best, total] = cars.get(name) ?? [0, 0, t, 0];
        if (fields.length !== 3 || !name || name.trim() !== name || name.includes('"')
                || !Number.isSafeInteger(n) || !Number.isSafeInteger(t)
                || n <= last || t < 1 || t > 86400000) throw Error("invalid lap");
        cars.set(name, [n, count + 1, Math.min(t, best), total + t]);
    }
    const results = [...cars].map(([car, [, count, best, total]]) =>
        ({car, laps: count, best_ms: best, mean_ms: Math.floor(total / count)}));
    results.sort((a, b) => a.best_ms - b.best_ms || (a.car < b.car ? -1 : a.car > b.car ? 1 : 0));
    console.log(JSON.stringify({file: basename(file), results}));
}

function route(method, path, body) {
    if (method === "GET" && path === "/health") return [200, "text/plain", "ready"];
    if (method === "POST" && path === "/laps") {
        try {
            const { car, ms } = JSON.parse(body);
            if (typeof car === "string" && car && Number.isSafeInteger(ms) && ms > 0)
                return [201, "application/json", JSON.stringify({car, ms})];
        } catch { /* invalid JSON */ }
        return [400, "text/plain", "invalid lap"];
    }
    return [404, "text/plain", "not found"];
}

async function serve(limit) {
    const { createServer } = await import("node:http");
    const server = createServer((req, res) => {
        let body = "";
        req.setEncoding("utf8");
        req.on("data", chunk => {body += chunk;});
        req.on("end", () => {
            const [status, type, text] = route(req.method, req.url, body);
            res.sendDate = false;
            res.writeHead(status, {
                "Content-Type": type, "Content-Length": Buffer.byteLength(text), "Connection": "close"
            });
            res.end(text);
            if (--limit === 0) server.close();
        });
    });
    server.listen(0, "127.0.0.1", () => console.log(server.address().port));
}

if (process.argv[2] === "laps") laps(process.argv[3]);
else await serve(Number(process.argv[3]));
