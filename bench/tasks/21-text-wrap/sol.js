const [first, ...rest] = require("fs").readFileSync(0, "utf8").split("\n");
const width = parseInt(first);
const paragraphs = rest
  .join("\n")
  .split(/\n\s*\n/)
  .map((paragraph) => paragraph.split(/\s+/).filter(Boolean))
  .filter((words) => words.length > 0);

const wrap = (words) => {
  const lines = [];
  let line = "";
  for (const word of words) {
    if (line && line.length + 1 + word.length > width) {
      lines.push(line);
      line = word;
    } else {
      line = line ? `${line} ${word}` : word;
    }
  }
  lines.push(line);
  return lines.join("\n");
};

console.log(paragraphs.map(wrap).join("\n\n"));
