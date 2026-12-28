"""Shop back office. Reads events.txt, one command per line, and prints the answers. All amounts are in cents."""
from dataclasses import dataclass, field

TIERS = {"basic": 0, "silver": 5, "gold": 10}
SHIPPING = 500
FREE_SHIPPING_FROM = 5000
BULK_FROM = 10
BULK_PERCENT = 5
CANCEL_FEE_PERCENT = 10


class Refused(Exception):
    pass


@dataclass
class Product:
    price: int
    stock: int


@dataclass
class Customer:
    tier: str
    points: int = 0
    spent: int = 0


@dataclass
class Item:
    sku: str
    qty: int
    price: int
    returned: int = 0
    amount: int = 0


@dataclass
class Order:
    id: str
    customer: str
    items: list[Item]
    subtotal: int
    net: int
    shipping: int
    status: str = "open"


@dataclass
class Shop:
    products: dict[str, Product] = field(default_factory=dict)
    customers: dict[str, Customer] = field(default_factory=dict)
    coupons: dict[str, int] = field(default_factory=dict)
    coupon_until: dict[str, int] = field(default_factory=dict)
    orders: dict[str, Order] = field(default_factory=dict)
    revenue: int = 0
    day: int = 1


def number(text: str, low: int) -> int:
    if not (text.isascii() and text.isdigit()) or len(text) > 9 or int(text) < low:
        raise Refused(f"bad number {text}")
    return int(text)


def percent_of(amount: int, percent: int) -> int:
    """Rounds half up."""
    return (amount * percent + 50) // 100


def line_amount(price: int, qty: int) -> int:
    amount = price * qty
    if qty >= BULK_FROM:
        amount -= percent_of(amount, BULK_PERCENT)
    return amount


def points_for(tier: str, amount: int) -> int:
    points = amount // 100
    return points * 2 if tier == "gold" else points


def parse_items(shop: Shop, words: list[str]) -> list[Item]:
    if not words:
        raise Refused("no items")
    items: list[Item] = []
    for word in words:
        parts = word.split(":")
        if len(parts) != 2:
            raise Refused(f"bad item {word}")
        sku, qty = parts[0], number(parts[1], 1)
        if sku not in shop.products:
            raise Refused(f"no product {sku}")
        if any(i.sku == sku for i in items):
            raise Refused(f"twice {sku}")
        price = shop.products[sku].price
        items.append(Item(sku, qty, price, amount=line_amount(price, qty)))
    return items


def find_order(shop: Shop, id: str) -> Order:
    if id not in shop.orders:
        raise Refused(f"no order {id}")
    return shop.orders[id]


def product(shop: Shop, sku: str, price: str, stock: str) -> str:
    amount, count = number(price, 1), number(stock, 0)
    if sku in shop.products:
        shop.products[sku].price = amount
        shop.products[sku].stock += count
    else:
        shop.products[sku] = Product(amount, count)
    return f"{sku} costs {amount}, stock {shop.products[sku].stock}"


def customer(shop: Shop, name: str, tier: str) -> str:
    if tier not in TIERS:
        raise Refused(f"no tier {tier}")
    if name in shop.customers:
        shop.customers[name].tier = tier
    else:
        shop.customers[name] = Customer(tier)
    return f"{name} is {tier}"


def coupon(shop: Shop, code: str, percent: str, lastday: str | None = None) -> str:
    value = number(percent, 1)
    if value > 50:
        raise Refused(f"too much {value}")
    shop.coupons[code] = value
    if lastday is None:
        shop.coupon_until.pop(code, None)
        return f"coupon {code} {value}%"
    until = number(lastday, 1)
    shop.coupon_until[code] = until
    return f"coupon {code} {value}% until day {until}"


def set_day(shop: Shop, day: str) -> str:
    value = number(day, 1)
    if value < shop.day:
        raise Refused("day cannot go back")
    shop.day = value
    return f"day {value}"


def price_items(shop: Shop, name: str, code: str, items: list[Item]) -> tuple[int, int]:
    """Returns the subtotal of the reduced lines and the net price after the tier discount and the coupon."""
    subtotal = sum(i.amount for i in items)
    net = subtotal - percent_of(subtotal, TIERS[shop.customers[name].tier])
    if code != "-":
        if code not in shop.coupons:
            raise Refused(f"no coupon {code}")
        if code in shop.coupon_until and shop.day > shop.coupon_until[code]:
            raise Refused(f"coupon {code} expired")
        net -= percent_of(net, shop.coupons[code])
    return subtotal, net


def quote(shop: Shop, name: str, code: str, words: list[str]) -> str:
    items = parse_items(shop, words)
    if name not in shop.customers:
        raise Refused(f"no customer {name}")
    _, net = price_items(shop, name, code, items)
    shipping = 0 if net >= FREE_SHIPPING_FROM else SHIPPING
    short = [i.sku for i in items if i.qty > shop.products[i.sku].stock]
    note = f", short of {' '.join(short)}" if short else ""
    return f"quote {net} + {shipping}{note}"


def order(shop: Shop, id: str, name: str, code: str, words: list[str]) -> str:
    if id in shop.orders:
        raise Refused(f"order {id} exists")
    if name not in shop.customers:
        raise Refused(f"no customer {name}")
    items = parse_items(shop, words)
    for i in items:
        if i.qty > shop.products[i.sku].stock:
            raise Refused(f"short of {i.sku}")
    subtotal, net = price_items(shop, name, code, items)
    shipping = SHIPPING
    if net >= FREE_SHIPPING_FROM or shop.customers[name].tier == "gold":
        shipping = 0
    for i in items:
        shop.products[i.sku].stock -= i.qty
    shop.orders[id] = Order(id, name, items, subtotal, net, shipping)
    return f"order {id} {net} + {shipping}"


def pay(shop: Shop, id: str, amount: str) -> str:
    o, paid = find_order(shop, id), number(amount, 1)
    if o.status != "open":
        raise Refused(f"order {id} is {o.status}")
    if paid != o.net + o.shipping:
        raise Refused(f"wrong amount, expected {o.net + o.shipping}")
    c = shop.customers[o.customer]
    c.points += points_for(c.tier, o.net)
    c.spent += o.net
    shop.revenue += paid
    o.status = "paid"
    return f"paid {id}, {o.customer} has {c.points} points"


def ship(shop: Shop, id: str) -> str:
    o = find_order(shop, id)
    if o.status != "paid":
        raise Refused(f"order {id} is {o.status}")
    o.status = "shipped"
    return f"shipped {id}"


def cancel(shop: Shop, id: str) -> str:
    o = find_order(shop, id)
    if o.status not in ("open", "paid"):
        raise Refused(f"order {id} is {o.status}")
    refund = 0
    if o.status == "paid":
        c = shop.customers[o.customer]
        fee = percent_of(o.net, CANCEL_FEE_PERCENT) if c.tier == "basic" else 0
        refund = o.net + o.shipping - fee
        c.points = max(0, c.points - points_for(c.tier, o.net))
        c.spent -= o.net - fee
        shop.revenue -= refund
    for i in o.items:
        shop.products[i.sku].stock += i.qty
    o.status = "cancelled"
    return f"cancelled {id}, refund {refund}"


def give_back(shop: Shop, id: str, sku: str, qty: str) -> str:
    """A return refunds the share of the net price that the units had in the subtotal, rounded down. Shipping is kept."""
    o, count = find_order(shop, id), number(qty, 1)
    if o.status != "shipped":
        raise Refused(f"order {id} is {o.status}")
    item = next((i for i in o.items if i.sku == sku), None)
    if item is None:
        raise Refused(f"no {sku} in order {id}")
    if item.returned + count > item.qty:
        raise Refused(f"only {item.qty - item.returned} left")
    refund = o.net * (item.amount * count) // (o.subtotal * item.qty)
    item.returned += count
    shop.products[sku].stock += count
    c = shop.customers[o.customer]
    c.points = max(0, c.points - points_for(c.tier, refund))
    c.spent -= refund
    shop.revenue -= refund
    return f"returned {count} {sku}, refund {refund}"


def report(shop: Shop) -> str:
    lines = [f"revenue {shop.revenue}"]
    for sku, p in sorted(shop.products.items()):
        held = sum(i.qty for o in shop.orders.values() if o.status in ("open", "paid") for i in o.items if i.sku == sku)
        lines.append(f"{sku} {p.stock} in stock, {held} held")
    ranked = sorted(shop.customers.items(), key=lambda e: (-e[1].spent, e[0]))
    for name, c in ranked:
        lines.append(f"{name} {c.tier} spent {c.spent}, {c.points} points")
    waiting = [o.id for o in sorted(shop.orders.values(), key=lambda o: o.id) if o.status == "open"]
    lines.append(f"unpaid {' '.join(waiting)}" if waiting else "unpaid none")
    return "\n".join(lines)


def run(shop: Shop, line: str) -> str:
    match line.split(" "):
        case ["product", sku, price, stock]:
            return product(shop, sku, price, stock)
        case ["customer", name, tier]:
            return customer(shop, name, tier)
        case ["coupon", code, percent]:
            return coupon(shop, code, percent)
        case ["coupon", code, percent, lastday]:
            return coupon(shop, code, percent, lastday)
        case ["day", day]:
            return set_day(shop, day)
        case ["quote", name, code, *words]:
            return quote(shop, name, code, words)
        case ["order", id, name, code, *words]:
            return order(shop, id, name, code, words)
        case ["pay", id, amount]:
            return pay(shop, id, amount)
        case ["ship", id]:
            return ship(shop, id)
        case ["cancel", id]:
            return cancel(shop, id)
        case ["return", id, sku, qty]:
            return give_back(shop, id, sku, qty)
        case ["report"]:
            return report(shop)
        case _:
            raise Refused("bad command")


def answers(text: str) -> list[str]:
    shop, out = Shop(), []
    for n, line in enumerate(text.splitlines(), 1):
        if line == "":
            continue
        try:
            out.append(run(shop, line))
        except Refused as e:
            out.append(f"line {n} refused: {e}")
    return out


def main() -> None:
    with open("events.txt") as f:
        for answer in answers(f.read()):
            print(answer)


if __name__ == "__main__":
    main()
