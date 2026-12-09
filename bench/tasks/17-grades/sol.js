const lines = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
const students = new Map();
const subjects = new Map();
for (const line of lines) {
  const [name, subject, scoreText] = line.split(",");
  const score = Number(scoreText);
  const student = students.get(name) ?? { sum: 0, count: 0 };
  student.sum += score;
  student.count++;
  students.set(name, student);
  const best = subjects.get(subject);
  if (
    !best ||
    score > best.score ||
    (score === best.score && name < best.name)
  ) {
    subjects.set(subject, { name, score });
  }
}

const out = [...students]
  .map(([name, { sum, count }]) => [name, sum / count])
  .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
  .map(([name, average]) => `${name} ${average.toFixed(2)}`);
out.push("---");
for (const subject of [...subjects.keys()].sort()) {
  const { name, score } = subjects.get(subject);
  out.push(`${subject} ${name} ${score}`);
}
console.log(out.join("\n"));
