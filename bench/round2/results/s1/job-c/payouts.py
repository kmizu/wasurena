"""Pays everybody in payouts.csv, mails each of them, and closes the day with the total."""
import json
import urllib.request

BANK = "http://127.0.0.1:18777/s1-c"


def post(path: str, body: dict) -> str:
    request = urllib.request.Request(f"{BANK}/{path}", json.dumps(body).encode(), method="POST")
    with urllib.request.urlopen(request) as response:
        return response.read().decode()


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
    total = 0
    for id, name, amount in rows:
        value = cents(amount)
        ref = post("pay", {"id": id, "name": name, "cents": value})
        post("mail", {"id": id, "text": f"{greeting(name)}, we paid you {amount} EUR, reference {ref}."})
        total += value
        print(f"{id} done, reference {ref}", flush=True)
    post("close", {"count": len(rows), "total": total})
    print(f"closed with {total}", flush=True)


if __name__ == "__main__":
    main()
