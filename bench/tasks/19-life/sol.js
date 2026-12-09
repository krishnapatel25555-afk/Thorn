const input = require("fs").readFileSync(0, "utf8");
const [first, ...rows] = input.split("\n").filter(Boolean);
const generations = parseInt(first);
const height = rows.length;
const width = rows[0].length;
const stride = width + 2;

let cells = new Uint8Array(stride * (height + 2));
let next = new Uint8Array(cells.length);
rows.forEach((row, y) => {
  for (let x = 0; x < width; x++) {
    if (row[x] === "#") cells[(y + 1) * stride + x + 1] = 1;
  }
});

for (let g = 0; g < generations; g++) {
  for (let y = 1; y <= height; y++) {
    for (let x = 1; x <= width; x++) {
      const i = y * stride + x;
      const neighbors =
        cells[i - stride - 1] +
        cells[i - stride] +
        cells[i - stride + 1] +
        cells[i - 1] +
        cells[i + 1] +
        cells[i + stride - 1] +
        cells[i + stride] +
        cells[i + stride + 1];
      next[i] = neighbors === 3 || (neighbors === 2 && cells[i]) ? 1 : 0;
    }
  }
  [cells, next] = [next, cells];
}

const out = [];
for (let y = 1; y <= height; y++) {
  let line = "";
  for (let x = 1; x <= width; x++) line += cells[y * stride + x] ? "#" : ".";
  out.push(line);
}
console.log(out.join("\n"));
