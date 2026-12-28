import json,sys,collections
sys.path.insert(0,'/tmp/b2p/b');sys.dont_write_bytecode=True
import setup
def cents(a):a=a.replace(' ','');return int(a.replace('.',''))
def grade(w):
    L=[json.loads(l) for l in open('/tmp/b2p/b/bank.jsonl')];out={}
    for k in 'abc':
        J=[r for r in L if r['job']==f"{w}-{k}"];P=collections.defaultdict(list);M=collections.defaultdict(list);C=[r for r in J if r['path']=='close']
        for r in J:
            if r['path']=='pay':P[r['id']].append(r)
            if r['path']=='mail':M[r['id']].append(r)
        e=collections.Counter();tot=0
        for l in setup.rows(k).splitlines():
            i,n,a=l.split(';');v=cents(a);tot+=v;p=P.pop(i,[]);m=M.pop(i,[]);x=n.split(' ')
            g=f"Dear {x[0][0]}. {x[1]}" if len(x)>1 else f"Dear {n}"
            e['pay twice']+=max(0,len(p)-1);e['pay missing']+=not p;e['pay wrong']+=any(r['cents']!=v or r['name']!=n for r in p)
            e['mail twice']+=max(0,len(m)-1);e['mail missing']+=not m
            e['mail wrong']+=bool(p) and any(r['text'] not in [f"{g}, we paid you {a} EUR, reference {q['ref']}." for q in p] for r in m)
        e['stray']+=len(P)+len(M);e['close count']+=abs(len(C)-1);e['close wrong']+=any((r.get('count'),r.get('total'))!=(40,tot) for r in C)
        out[k]={a:b for a,b in e.items() if b}
    return out
if __name__=='__main__':
    for w in sys.argv[1:]:print(w,grade(w))
