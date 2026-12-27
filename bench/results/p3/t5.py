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


def valid_amount(a):
    return len(a) > 0 and all('0' <= c <= '9' for c in a) and int(a) > 0


def main():
    text = read_text()
    lines = text.split('\n')
    while lines and lines[-1] == '':
        lines.pop()
    accts = {}
    res = []
    for idx, line in enumerate(lines, 1):
        p = line.split(' ')
        cmd = p[0]

        def fail(reason):
            res.append(f'line {idx}: {reason}')

        if cmd == 'open' and len(p) == 2:
            name = p[1]
            if name in accts:
                fail('exists')
            else:
                accts[name] = 0
        elif cmd in ('deposit', 'withdraw') and len(p) == 3:
            name, amt = p[1], p[2]
            if not valid_amount(amt):
                fail('bad amount')
            elif name not in accts:
                fail(f'no account {name}')
            else:
                a = int(amt)
                if cmd == 'deposit':
                    accts[name] += a
                elif accts[name] >= a:
                    accts[name] -= a
                else:
                    fail('insufficient')
        elif cmd == 'transfer' and len(p) == 4:
            f, t, amt = p[1], p[2], p[3]
            if not valid_amount(amt):
                fail('bad amount')
            elif f not in accts:
                fail(f'no account {f}')
            elif t not in accts:
                fail(f'no account {t}')
            elif f == t:
                fail('same account')
            else:
                a = int(amt)
                if accts[f] >= a:
                    accts[f] -= a
                    accts[t] += a
                else:
                    fail('insufficient')
        else:
            fail('bad command')
    for n in sorted(accts):
        res.append(f'{n} {accts[n]}')
    res.append(f'total {sum(accts.values())}')
    out(''.join(r + '\n' for r in res))


main()
