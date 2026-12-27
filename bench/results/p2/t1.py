import re
from collections import Counter


def main():
    with open('input.txt', 'rb') as f:
        data = f.read()
    nl = data.find(b'\n')
    if nl == -1:
        first, rest = data, b''
    else:
        first, rest = data[:nl], data[nl + 1:]
    k = int(first.strip())
    words = re.findall(rb'[A-Za-z]+', rest)
    cnt = Counter(w.decode('ascii').lower() for w in words)
    if not cnt:
        print('none')
        return
    items = sorted(cnt.items(), key=lambda x: (-x[1], x[0]))[:k]
    print('\n'.join(f'{w} {c}' for w, c in items))


main()
