import sys


def parse(text):
    records = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] == '\n':
            i += 1
            continue
        rec = []
        while True:
            if i < n and text[i] == '"':
                i += 1
                buf = []
                while i < n:
                    c = text[i]
                    if c == '"':
                        if i + 1 < n and text[i + 1] == '"':
                            buf.append('"')
                            i += 2
                        else:
                            i += 1
                            break
                    else:
                        buf.append(c)
                        i += 1
                rec.append(''.join(buf))
            else:
                start = i
                while i < n and text[i] not in ',\n':
                    i += 1
                rec.append(text[start:i])
            if i >= n:
                break
            if text[i] == ',':
                i += 1
                continue
            i += 1  # consume newline
            break
        records.append(rec)
    return records


def main():
    with open('input.txt', encoding='utf-8', newline='') as f:
        text = f.read()
    records = parse(text)
    if not records:
        return
    header = records[0]
    out = []
    for num, rec in enumerate(records[1:], 1):
        out.append(f'record {num}')
        for j, col in enumerate(header):
            if j < len(rec):
                val = rec[j].replace('\n', '\\n')
                out.append(f'  {col}={val}')
            else:
                out.append(f'  {col} missing')
        if len(rec) > len(header):
            out.append(f'  extra {len(rec) - len(header)}')
    if out:
        sys.stdout.write(''.join(line + '\n' for line in out))


main()
