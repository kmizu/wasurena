import sys
import re
from collections import Counter


def read_text():
    try:
        with open('input.txt', 'rb') as f:
            data = f.read()
    except OSError:
        data = sys.stdin.buffer.read()
    return data.decode('latin-1')


def out(s):
    sys.stdout.buffer.write(s.encode('latin-1'))


def main():
    text = read_text()
    lines = text.split('\n')
    while lines and lines[-1] == '':
        lines.pop()
    if not lines:
        out('none\n')
        return
    k = int(lines[0].strip())
    body = '\n'.join(lines[1:])
    words = re.findall(r'[A-Za-z]+', body)
    cnt = Counter(w.lower() for w in words)
    if not cnt:
        out('none\n')
        return
    items = sorted(cnt.items(), key=lambda x: (-x[1], x[0]))[:k]
    out(''.join(f'{w} {c}\n' for w, c in items))


main()
