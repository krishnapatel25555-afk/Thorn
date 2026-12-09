# 14 CSV sales report

The input is CSV with the header `region,product,units,price` followed by data rows. Fields never
contain commas or quotes. `units` is a non-negative integer, `price` a decimal with at most two decimals.
A product may appear in several rows of the same region.

For every region compute its revenue (sum of `units * price`), its total units, and its top product
(the product with the highest revenue in that region; ties go to the alphabetically smallest product).
Print one line per region as `region revenue units product`, with revenue printed with exactly two
decimals. Order regions by revenue descending, then by name ascending.

### Example input
```
region,product,units,price
north,apple,10,1.50
south,apple,5,1.50
north,pear,3,2.00
south,kiwi,20,0.25
north,kiwi,4,0.25
```
### Example output
```
north 22.00 17 apple
south 12.50 25 apple
```
