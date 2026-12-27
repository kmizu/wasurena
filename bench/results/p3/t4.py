import sys
import heapq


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
    deps = {}
    for line in text.split('\n'):
        line = line.strip()
        if not line:
            continue
        name, _, rest = line.partition(':')
        name = name.strip()
        ds = set(rest.split())
        deps.setdefault(name, set()).update(ds)
        for d in ds:
            deps.setdefault(d, set())
    indeg = {n: len(deps[n]) for n in deps}
    dependents = {n: [] for n in deps}
    for n in deps:
        for d in deps[n]:
            dependents[d].append(n)
    heap = [n for n in deps if indeg[n] == 0]
    heapq.heapify(heap)
    order = []
    while heap:
        n = heapq.heappop(heap)
        order.append(n)
        for m in dependents[n]:
            indeg[m] -= 1
            if indeg[m] == 0:
                heapq.heappush(heap, m)
    if len(order) < len(deps):
        done = set(order)
        bad = sorted(n for n in deps if n not in done)
        out('cycle: ' + ' '.join(bad) + '\n')
    else:
        out(''.join(n + '\n' for n in order))


main()
