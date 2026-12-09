const lines = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
const levels = { ERROR: 0, WARN: 0, INFO: 0, DEBUG: 0 };
const hours = new Array(24).fill(0);
const errors = new Map();
for (const line of lines) {
  const hour = parseInt(line.slice(11, 13));
  const rest = line.slice(20);
  const space = rest.indexOf(" ");
  const level = rest.slice(0, space);
  levels[level]++;
  hours[hour]++;
  if (level === "ERROR") {
    const message = rest.slice(space + 1);
    errors.set(message, (errors.get(message) ?? 0) + 1);
  }
}

const out = Object.entries(levels).map(([level, count]) => `${level} ${count}`);
const busiest = hours.indexOf(Math.max(...hours));
out.push(`busiest ${String(busiest).padStart(2, "0")} ${hours[busiest]}`);
const topErrors = [...errors]
  .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
  .slice(0, 3);
for (const [message, count] of topErrors) out.push(`${count} ${message}`);
console.log(out.join("\n"));
