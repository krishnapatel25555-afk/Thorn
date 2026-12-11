# 27 Order report

The input has two comma-separated tables. The line `products` starts the first; after its header
line `id,name,category,price`, each line is a product (price in cents). The line `orders` starts the
second; after its header line `order,customer,product,qty,date`, each line is one order line: an id,
a customer name, a product id, a quantity and a date `YYYY-MM-DD`. Fields never contain commas. Every
order names a listed product. The revenue of an order line is qty × the product's price.

Print four sections. Money is printed in dollars with two decimals (`1234.05` for 123405 cents).

1. `categories`, then one line per category that has orders: `category revenue units`, by revenue
   descending, then by name ascending.
2. `months`, then one line per month that has orders: `YYYY-MM revenue lines`, months ascending,
   where `lines` is the number of order lines.
3. `top customers`, then the five customers with the most revenue (fewer if there are fewer):
   `name revenue lines`, by revenue descending, then by name ascending.
4. `top products`, then the five products with the most units: `id units name`, by units descending,
   then by id ascending.

### Example input
```
products
id,name,category,price
P1,red pen,office,150
P2,stapler,office,899
P3,ball,toys,1000
orders
order,customer,product,qty,date
O1,ann,P1,4,2024-01-05
O2,bob,P3,1,2024-02-10
O3,ann,P2,1,2024-01-30
O4,cy,P3,2,2023-12-31
```
### Example output
```
categories
toys 30.00 3
office 14.99 5
months
2023-12 20.00 1
2024-01 14.99 2
2024-02 10.00 1
top customers
cy 20.00 1
ann 14.99 2
bob 10.00 1
top products
P1 4 red pen
P3 3 ball
P2 1 stapler
```
