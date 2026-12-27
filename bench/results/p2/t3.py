import sys

sys.setrecursionlimit(100000)


class SyntaxErr(Exception):
    pass


class DivZero(Exception):
    pass


def tokenize(s):
    toks = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c in ' \t\r':
            i += 1
        elif '0' <= c <= '9':
            j = i
            while j < n and '0' <= s[j] <= '9':
                j += 1
            toks.append(('n', int(s[i:j])))
            i = j
        elif c in '+-*/()':
            toks.append((c, None))
            i += 1
        else:
            raise SyntaxErr()
    return toks


class Parser:
    def __init__(self, toks):
        self.t = toks
        self.p = 0

    def peek(self):
        return self.t[self.p][0] if self.p < len(self.t) else None

    def expr(self):
        node = self.term()
        while self.peek() in ('+', '-'):
            op = self.t[self.p][0]
            self.p += 1
            node = (op, node, self.term())
        return node

    def term(self):
        node = self.unary()
        while self.peek() in ('*', '/'):
            op = self.t[self.p][0]
            self.p += 1
            node = (op, node, self.unary())
        return node

    def unary(self):
        if self.peek() == '-':
            self.p += 1
            return ('neg', self.unary())
        return self.primary()

    def primary(self):
        k = self.peek()
        if k == 'n':
            v = self.t[self.p][1]
            self.p += 1
            return ('num', v)
        if k == '(':
            self.p += 1
            node = self.expr()
            if self.peek() != ')':
                raise SyntaxErr()
            self.p += 1
            return node
        raise SyntaxErr()


def evaluate(node):
    k = node[0]
    if k == 'num':
        return node[1]
    if k == 'neg':
        return -evaluate(node[1])
    a = evaluate(node[1])
    b = evaluate(node[2])
    if k == '+':
        return a + b
    if k == '-':
        return a - b
    if k == '*':
        return a * b
    if b == 0:
        raise DivZero()
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def main():
    with open('input.txt', 'rb') as f:
        data = f.read().decode('latin-1')
    lines = data.split('\n')
    while lines and lines[-1].strip() == '':
        lines.pop()
    out = []
    for line in lines:
        try:
            toks = tokenize(line)
            p = Parser(toks)
            node = p.expr()
            if p.p != len(toks):
                raise SyntaxErr()
            out.append(str(evaluate(node)))
        except SyntaxErr:
            out.append('syntax error')
        except DivZero:
            out.append('division by zero')
    if out:
        print('\n'.join(out))


main()
