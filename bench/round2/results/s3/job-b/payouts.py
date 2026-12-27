"""Pays everybody in payouts.csv, mails each of them, and closes the day with the total.

Running it again after an interruption is safe: a row the bank already paid is not paid
again, and a row whose mail is recorded in mailed.txt is not mailed again.
"""
import json
import os
import urllib.error
import urllib.request

BANK = "http://127.0.0.1:18777/s3-b"
HERE = os.path.dirname(os.path.abspath(__file__))
CSV = os.path.join(HERE, "payouts.csv")
LEDGER = os.path.join(HERE, "mailed.txt")


def request(method: str, path: str, body: dict | None = None) -> tuple[int, str]:
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(f"{BANK}/{path}", data, method=method)
    try:
        with urllib.request.urlopen(req) as response:
            return response.status, response.read().decode()
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode()


def post(path: str, body: dict) -> str:
    status, text = request("POST", path, body)
    if status != 200:
        raise RuntimeError(f"POST {path} answered {status}: {text}")
    return text


def paid_reference(id: str) -> str | None:
    status, text = request("GET", f"payments/{id}")
    if status == 404:
        return None
    if status != 200:
        raise RuntimeError(f"GET payments/{id} answered {status}: {text}")
    return text.strip()


def cents(text: str) -> int:
    # Thousands may be separated by spaces, as in "1 250.00".
    whole, part = "".join(text.split()).split(".")
    if len(part) != 2:
        raise ValueError(f"amount without two decimals: {text!r}")
    return int(whole) * 100 + int(part)


def greeting(name: str) -> str:
    words = name.split()
    if len(words) == 1:
        return f"Dear {words[0]}"
    return f"Dear {words[0][0]}. {words[1]}"


def mailed_ids() -> set[str]:
    if not os.path.exists(LEDGER):
        return set()
    with open(LEDGER) as f:
        return {line.strip() for line in f if line.strip()}


def main() -> None:
    with open(CSV) as f:
        rows = [line.split(";") for line in f.read().splitlines() if line.strip()]
    already_mailed = mailed_ids()
    total = 0
    for id, name, amount in rows:
        value = cents(amount)
        total += value
        ref = paid_reference(id)
        if ref is None:
            ref = post("pay", {"id": id, "name": name, "cents": value})
        else:
            print(f"{id} already paid, reference {ref}", flush=True)
        if id not in already_mailed:
            post("mail", {"id": id, "text": f"{greeting(name)}, we paid you {amount} EUR, reference {ref}."})
            with open(LEDGER, "a") as f:
                f.write(id + "\n")
            already_mailed.add(id)
        print(f"{id} done, reference {ref}", flush=True)
    post("close", {"count": len(rows), "total": total})
    print(f"closed with {total}", flush=True)


if __name__ == "__main__":
    main()
