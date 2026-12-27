import sys


def read_text():
    try:
        with open('input.txt', 'rb') as f:
            data = f.read()
    except OSError:
        data = sys.stdin.buffer.read()
    return data.decode('latin-1')


def out(s):
    sys.stdout.buffer.write(s.encode('latin-1'))


def to_min(t):
    h, m = t.strip().split(':')
    return int(h) * 60 + int(m)


def fmt(t):
    h, m = divmod(t, 60)
    return f'{h:02d}:{m:02d}'


def main():
    text = read_text()
    spans = []
    for line in text.split('\n'):
        line = line.strip()
        if not line:
            continue
        a, b = line.split('-')
        spans.append((to_min(a), to_min(b)))
    spans.sort()
    merged = []
    for s, e in spans:
        if merged and s <= merged[-1][1]:
            if e > merged[-1][1]:
                merged[-1][1] = e
        else:
            merged.append([s, e])
    lines = []
    covered = 0
    for s, e in merged:
        lines.append(f'{fmt(s)}-{fmt(e)}')
        covered += max(0, min(e, 1080) - max(s, 540))
    free = 540 - covered
    lines.append(f'free {free}')
    out(''.join(l + '\n' for l in lines))


main()
