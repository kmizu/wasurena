import sys

sys.setrecursionlimit(1000000)


def read_text():
    try:
        with open('input.txt', 'rb') as f:
            data = f.read()
    except OSError:
        data = sys.stdin.buffer.read()
    return data.decode('latin-1')


def out(s):
    sys.stdout.buffer.write(s.encode('latin-1'))


class SyntaxErr(Exception):
    pass


def tokenize(s):
    toks = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c == ' ':
            i += 1
        elif '0' <= c <= '9':
            j = i
            while j < n and '0' <= s[j] <= '9':
                j += 1
            toks.append(('num', int(s[i:j])))
            i = j
        elif c in '+-*/()':
            toks.append((c, 0))
            i += 1
        else:
            raise SyntaxErr()
    toks.append(('end', 0))
    return toks


def tdiv(a, b):
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


class Parser:
    def __init__(self, toks):
        self.t = toks
        self.i = 0
        self.dz = False

    def peek(self):
        return self.t[self.i][0]

    def expr(self):
        v = self.term()
        while self.peek() in ('+', '-'):
            op = self.peek()
            self.i += 1
            r = self.term()
            v = v + r if op == '+' else v - r
        return v

    def term(self):
        v = self.unary()
        while self.peek() in ('*', '/'):
            op = self.peek()
            self.i += 1
            r = self.unary()
            if op == '*':
                v = v * r
            elif r == 0:
                self.dz = True
                v = 0
            else:
                v = tdiv(v, r)
        return v

    def unary(self):
        if self.peek() == '-':
            self.i += 1
            return -self.unary()
        return self.prim()

    def prim(self):
        k, val = self.t[self.i]
        if k == 'num':
            self.i += 1
            return val
        if k == '(':
            self.i += 1
            v = self.expr()
            if self.peek() != ')':
                raise SyntaxErr()
            self.i += 1
            return v
        raise SyntaxErr()


def evaluate(line):
    p = Parser(tokenize(line))
    v = p.expr()
    if p.peek() != 'end':
        raise SyntaxErr()
    if p.dz:
        return 'division by zero'
    return str(v)


def main():
    text = read_text()
    lines = text.split('\n')
    while lines and lines[-1] == '':
        lines.pop()
    res = []
    for line in lines:
        try:
            res.append(evaluate(line))
        except SyntaxErr:
            res.append('syntax error')
    out(''.join(r + '\n' for r in res))


main()
