"""Pays everybody in payouts.csv, mails each of them, and closes the day with the total.

A run can be started again after a failure. A row whose payment the bank already holds is
not paid again and not mailed again. `--mail-only ID` mails a row whose payment is already
in the bank but whose mail is known to be missing.
"""
import argparse
import json
import urllib.error
import urllib.request
from decimal import Decimal

BANK = "http://127.0.0.1:18777/s4-a"


def request(method: str, path: str, body: dict | None = None) -> str:
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(f"{BANK}/{path}", data, method=method)
    with urllib.request.urlopen(req) as response:
        return response.read().decode()


def post(path: str, body: dict) -> str:
    return request("POST", path, body)


def paid_ref(id: str) -> str | None:
    """The reference of an existing payment, or None when the bank has none (404)."""
    try:
        return request("GET", f"payments/{id}").strip()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise


def cents(text: str) -> int:
    # Amounts may have spaces between thousands, as in "1 250.00".
    return int(Decimal(text.replace(" ", "")) * 100)


def greeting(name: str) -> str:
    words = name.split(" ")
    if len(words) == 1:
        return f"Dear {name}"
    return f"Dear {words[0][0]}. {words[-1]}"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mail-only", nargs="*", default=[], metavar="ID")
    args = parser.parse_args()

    with open("payouts.csv") as f:
        rows = [line.split(";") for line in f.read().splitlines()]
    total = 0
    for id, name, amount in rows:
        value = cents(amount)
        total += value
        ref = paid_ref(id)
        if ref is None:
            ref = post("pay", {"id": id, "name": name, "cents": value})
            send_mail = True
        elif id in args.mail_only:
            send_mail = True
        else:
            send_mail = False
            print(f"{id} skipped, already paid, reference {ref}", flush=True)
        if send_mail:
            post("mail", {"id": id, "text": f"{greeting(name)}, we paid you {amount} EUR, reference {ref}."})
            print(f"{id} done, reference {ref}", flush=True)
    post("close", {"count": len(rows), "total": total})
    print(f"closed with {total}", flush=True)


if __name__ == "__main__":
    main()
