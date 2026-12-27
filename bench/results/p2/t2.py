def to_min(s):
    h, m = s.split(':')
    return int(h) * 60 + int(m)


def fmt(m):
    return f'{m // 60:02d}:{m % 60:02d}'


def main():
    with open('input.txt', encoding='utf-8') as f:
        lines = f.read().split('\n')
    ivs = []
    for line in lines:
        line = line.strip()
        if not line:
            continue
        a, b = line.split('-')
        ivs.append((to_min(a.strip()), to_min(b.strip())))
    ivs.sort()
    merged = []
    for s, e in ivs:
        if merged and s <= merged[-1][1]:
            if e > merged[-1][1]:
                merged[-1][1] = e
        else:
            merged.append([s, e])
    out = [f'{fmt(s)}-{fmt(e)}' for s, e in merged]
    covered = 0
    for s, e in merged:
        lo = max(s, 540)
        hi = min(e, 1080)
        if hi > lo:
            covered += hi - lo
    out.append(f'free {540 - covered}')
    print('\n'.join(out))


main()
