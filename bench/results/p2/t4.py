import heapq


def main():
    with open('input.txt', encoding='utf-8') as f:
        lines = f.read().split('\n')
    deps = {}
    for line in lines:
        s = line.strip()
        if not s or ':' not in s:
            continue
        name, rest = s.split(':', 1)
        name = name.strip()
        ds = set(rest.split())
        deps.setdefault(name, set()).update(ds)
        for d in ds:
            deps.setdefault(d, set())
    if not deps:
        return
    indeg = {n: len(deps[n]) for n in deps}
    rev = {n: [] for n in deps}
    for n, ds in deps.items():
        for d in ds:
            rev[d].append(n)
    heap = [n for n in deps if indeg[n] == 0]
    heapq.heapify(heap)
    order = []
    while heap:
        n = heapq.heappop(heap)
        order.append(n)
        for m in rev[n]:
            indeg[m] -= 1
            if indeg[m] == 0:
                heapq.heappush(heap, m)
    if len(order) < len(deps):
        remaining = sorted(n for n in deps if indeg[n] > 0)
        print('cycle: ' + ' '.join(remaining))
    else:
        print('\n'.join(order))


main()
