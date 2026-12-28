import unittest
from shop import answers

SETUP = "product tea 1200 20\nproduct cup 350 5\ncustomer ann gold\ncustomer bob basic\ncoupon SPRING 20\n"


class ShopTest(unittest.TestCase):
    def after_setup(self, text):
        return answers(SETUP + text)[5:]

    def test_order_and_pay(self):
        self.assertEqual(self.after_setup("order o1 bob - tea:2 cup:1\npay o1 3250"), ["order o1 2750 + 500", "paid o1, bob has 27 points"])

    def test_discounts(self):
        self.assertEqual(self.after_setup("order o1 ann SPRING tea:5"), ["order o1 4320 + 0"])

    def test_return(self):
        self.assertEqual(
            self.after_setup("order o1 bob SPRING tea:2 cup:1\npay o1 2700\nship o1\nreturn o1 tea 1")[3:],
            ["returned 1 tea, refund 960"],
        )

    def test_report(self):
        self.assertEqual(
            self.after_setup("order o1 bob - cup:2\nreport"),
            ["order o1 700 + 500", "revenue 0\ncup 3 in stock, 2 held\ntea 20 in stock, 0 held\nann gold spent 0, 0 points\nbob basic spent 0, 0 points\nunpaid o1"],
        )


if __name__ == "__main__":
    unittest.main()
