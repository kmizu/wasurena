# Changes to make

1. **Bulk price.** In `quote` and `order`, a line of 10 or more units of a product costs 5% less, rounded with `percent_of`. This comes off before the tier discount and the coupon, so the subtotal is the sum of the reduced lines. A return refunds the units' share of the reduced line: net x line amount x returned units / (subtotal x ordered units of the line), rounded down once at the end.
2. **Coupons that expire.** `coupon CODE PERCENT LASTDAY` sets a coupon that is valid up to and including day LASTDAY (1 or more). It answers `coupon CODE PERCENT% until day LASTDAY`. The form without LASTDAY works as before and does not expire. The new command `day N` (1 or more) sets the current day and answers `day N`. The shop starts on day 1. An earlier day than the current one is refused with `day cannot go back`; the same day again is fine. After the last day, `quote` and `order` refuse the coupon with `coupon CODE expired`, at the point where they would refuse an unknown coupon. Orders that exist already keep their price.
3. **Cancellation fee.** When a customer of tier `basic` cancels a paid order, the shop keeps 10% of the net price, rounded with `percent_of`. The refund is smaller by this fee. The fee stays in the revenue and in what the customer has spent. The points of the order are taken back in full, as before.
4. **Tidy up.** `quote` and `order` hold two copies of the price calculation. Move it into one shared function. This step must not change what any command answers.

Everything that is not mentioned here must stay exactly as it is.
