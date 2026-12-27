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


def parse(text):
    records = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] == '\n':
            i += 1
            continue
        fields = []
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
                fields.append(''.join(buf))
            else:
                j = i
                while j < n and text[j] not in ',\n':
                    j += 1
                fields.append(text[i:j])
                i = j
            if i < n and text[i] == ',':
                i += 1
                continue
            break
        records.append(fields)
        if i < n and text[i] == '\n':
            i += 1
    return records


def esc(s):
    return s.replace('\n', '\\n')


def main():
    recs = parse(read_text())
    if not recs:
        return
    header = recs[0]
    lines = []
    for k, rec in enumerate(recs[1:], 1):
        lines.append(f'record {k}')
        for c, col in enumerate(header):
            if c < len(rec):
                lines.append(f'  {esc(col)}={esc(rec[c])}')
            else:
                lines.append(f'  {esc(col)} missing')
        if len(rec) > len(header):
            lines.append(f'  extra {len(rec) - len(header)}')
    if lines:
        out('\n'.join(lines) + '\n')


main()
