const input = require("fs").readFileSync(0, "utf8");
const lines = input.split("\n").filter(Boolean).slice(1);
const regions = new Map();
for (const line of lines) {
  const [region, product, units, price] = line.split(",");
  const cents = Number(units) * Math.round(parseFloat(price) * 100);
  if (!regions.has(region)) {
    regions.set(region, { revenue: 0, units: 0, products: new Map() });
  }
  const entry = regions.get(region);
  entry.revenue += cents;
  entry.units += Number(units);
  entry.products.set(product, (entry.products.get(product) ?? 0) + cents);
}

const formatMoney = (cents) =>
  `${Math.floor(cents / 100)}.${String(cents % 100).padStart(2, "0")}`;

const topProduct = (products) =>
  [...products].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))[0][0];

const result = [...regions]
  .sort((a, b) => b[1].revenue - a[1].revenue || (a[0] < b[0] ? -1 : 1))
  .map(
    ([region, { revenue, units, products }]) =>
      `${region} ${formatMoney(revenue)} ${units} ${topProduct(products)}`,
  );
console.log(result.join("\n"));
