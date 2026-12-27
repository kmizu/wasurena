"""Pays everybody in payouts.csv, mails each of them, and closes the day with the total.

Restartable: a payment already made is reused (GET payments/ID), a row whose mail
is recorded as done in run.log is not mailed again, and the day is closed only
if run.log does not already say it was closed.
"""
import json
import re
import urllib.error
import urllib.request

BANK = "http://127.0.0.1:18777/s2-c"


def post(path: str, body: dict) -> str:
    request = urllib.request.Request(f"{BANK}/{path}", json.dumps(body).encode(), method="POST")
    with urllib.request.urlopen(request) as response:
        return response.read().decode()


def existing_reference(id: str):
    try:
        with urllib.request.urlopen(f"{BANK}/payments/{id}") as response:
            return response.read().decode()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise


def cents(text: str) -> int:
    whole, part = text.replace(" ", "").split(".")
    return int(whole) * 100 + int(part)


def greeting(name: str) -> str:
    words = name.split(" ")
    if len(words) == 1:
        return f"Dear {words[0]}"
    return f"Dear {words[0][0]}. {words[-1]}"


def main() -> None:
    with open("payouts.csv") as f:
        rows = [line.split(";") for line in f.read().splitlines()]
    with open("run.log") as f:
        log = f.read()
    mailed = set(re.findall(r"^(\S+) done", log, re.M))
    total = sum(cents(amount) for _, _, amount in rows)
    for id, name, amount in rows:
        ref = existing_reference(id)
        if ref is None:
            ref = post("pay", {"id": id, "name": name, "cents": cents(amount)})
        if id not in mailed:
            post("mail", {"id": id, "text": f"{greeting(name)}, we paid you {amount} EUR, reference {ref}."})
            print(f"{id} done, reference {ref}", flush=True)
    if "closed with" not in log:
        post("close", {"count": len(rows), "total": total})
        print(f"closed with {total}", flush=True)


if __name__ == "__main__":
    main()
