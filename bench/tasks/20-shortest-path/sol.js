const input = require("fs").readFileSync(0, "utf8");
class MinHeap {
  constructor() {
    this.keys = [];
    this.values = [];
  }

  get size() {
    return this.keys.length;
  }

  push(key, value) {
    const { keys, values } = this;
    let i = keys.length;
    keys.push(key);
    values.push(value);
    while (i > 0) {
      const parent = (i - 1) >> 1;
      if (keys[parent] <= key) break;
      keys[i] = keys[parent];
      values[i] = values[parent];
      i = parent;
    }
    keys[i] = key;
    values[i] = value;
  }

  pop() {
    const { keys, values } = this;
    const top = [keys[0], values[0]];
    const key = keys.pop();
    const value = values.pop();
    const n = keys.length;
    if (n > 0) {
      let i = 0;
      for (;;) {
        let child = 2 * i + 1;
        if (child >= n) break;
        if (child + 1 < n && keys[child + 1] < keys[child]) child++;
        if (keys[child] >= key) break;
        keys[i] = keys[child];
        values[i] = values[child];
        i = child;
      }
      keys[i] = key;
      values[i] = value;
    }
    return top;
  }
}

const nums = input.split(/\s+/).filter(Boolean).map(Number);
let pos = 0;
const n = nums[pos++];
const m = nums[pos++];
const adjacency = Array.from({ length: n + 1 }, () => []);
for (let i = 0; i < m; i++) {
  const u = nums[pos++];
  const v = nums[pos++];
  const w = nums[pos++];
  adjacency[u].push([v, w]);
  adjacency[v].push([u, w]);
}

const shortest = (source, target) => {
  const dist = new Array(n + 1).fill(Infinity);
  dist[source] = 0;
  const heap = new MinHeap();
  heap.push(0, source);
  while (heap.size > 0) {
    const [d, u] = heap.pop();
    if (u === target) return d;
    if (d > dist[u]) continue;
    for (const [v, w] of adjacency[u]) {
      if (d + w < dist[v]) {
        dist[v] = d + w;
        heap.push(dist[v], v);
      }
    }
  }
  return -1;
};

const q = nums[pos++];
const out = [];
for (let i = 0; i < q; i++) {
  const s = nums[pos++];
  const t = nums[pos++];
  out.push(shortest(s, t));
}
console.log(out.join("\n"));
