def amount_ok(s):
    return len(s) > 0 and all('0' <= c <= '9' for c in s) and int(s) > 0


def main():
    with open('input.txt', encoding='utf-8') as f:
        data = f.read()
    lines = data.split('\n')
    while lines and lines[-1].strip() == '':
        lines.pop()
    accts = {}
    errs = []
    for idx, line in enumerate(lines, 1):
        p = line.split(' ')
        cmd = p[0]
        err = None
        if '' in p:
            err = 'bad command'
        elif cmd == 'open' and len(p) == 2:
            if p[1] in accts:
                err = 'exists'
            else:
                accts[p[1]] = 0
        elif cmd in ('deposit', 'withdraw') and len(p) == 3:
            name, amt = p[1], p[2]
            if not amount_ok(amt):
                err = 'bad amount'
            elif name not in accts:
                err = f'no account {name}'
            else:
                a = int(amt)
                if cmd == 'deposit':
                    accts[name] += a
                elif accts[name] < a:
                    err = 'insufficient'
                else:
                    accts[name] -= a
        elif cmd == 'transfer' and len(p) == 4:
            src, dst, amt = p[1], p[2], p[3]
            if not amount_ok(amt):
                err = 'bad amount'
            elif src not in accts:
                err = f'no account {src}'
            elif dst not in accts:
                err = f'no account {dst}'
            elif src == dst:
                err = 'same account'
            else:
                a = int(amt)
                if accts[src] < a:
                    err = 'insufficient'
                else:
                    accts[src] -= a
                    accts[dst] += a
        else:
            err = 'bad command'
        if err:
            errs.append(f'line {idx}: {err}')
    out = list(errs)
    for name in sorted(accts):
        out.append(f'{name} {accts[name]}')
    out.append(f'total {sum(accts.values())}')
    print('\n'.join(out))


main()
