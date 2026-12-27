import re,random
def t1(s):
    a=s.split("\n",1);k=int(a[0]);d={}
    for w in re.findall('[a-z]+',(a[1] if len(a)>1 else '').lower()):d[w]=d.get(w,0)+1
    r=sorted(d.items(),key=lambda x:(-x[1],x[0]))[:k];return "\n".join(f"{w} {c}" for w,c in r) or "none"
def t2(s):
    v=[]
    for l in s.split():
        a,b=[int(x[:2])*60+int(x[3:]) for x in l.split('-')];v.append((a,b))
    m=[]
    for a,b in sorted(v):
        if m and a<=m[-1][1]:m[-1][1]=max(b,m[-1][1])
        else:m.append([a,b])
    f=lambda t:f"{t//60:02}:{t%60:02}"
    free=540-sum(max(0,min(b,1080)-max(a,540)) for a,b in m)
    return "\n".join([f"{f(a)}-{f(b)}" for a,b in m]+[f"free {free}"])
def t3(s):
    out=[]
    for l in s.rstrip("\n").split("\n"):
        t=re.findall(r'\d+|[^ ]',l)
        i=0;dz=False
        class E(Exception):pass
        def pk():return t[i] if i<len(t) else None
        def ex():
            nonlocal i;v=te()
            while pk() in('+','-'):
                o=t[i];i+=1;w=te();v=v+w if o=='+' else v-w
            return v
        def te():
            nonlocal i,dz;v=un()
            while pk() in('*','/'):
                o=t[i];i+=1;w=un()
                if o=='*':v*=w
                elif w==0:dz=True;v=1
                else:q=abs(v)//abs(w);v=q if (v<0)==(w<0) else -q
            return v
        def un():
            nonlocal i
            if pk()=='-':i+=1;return -un()
            p=pk()
            if p=='(':
                i+=1;v=ex()
                if pk()!=')':raise E
                i+=1;return v
            if p and p.isdigit():i+=1;return int(p)
            raise E
        try:
            v=ex()
            if i<len(t):raise E
            out.append("division by zero" if dz else str(v))
        except E:out.append("syntax error")
    return "\n".join(out)
def t4(s):
    d={}
    for l in s.split("\n"):
        if l.strip():
            n,r=l.split(":");d[n]=set(r.split())
    for x in [y for v in d.values() for y in v]:d.setdefault(x,set())
    done=[]
    while True:
        r=[n for n in d if n not in done and d[n]<=set(done)]
        if not r:break
        done.append(min(r))
    return "\n".join(done) if len(done)==len(d) else "cycle: "+" ".join(sorted(set(d)-set(done)))
def t5(s):
    b={};o=[]
    n_={'open':2,'deposit':3,'withdraw':3,'transfer':4}
    def go(l):
        w=l.split(" ")
        if w[0] not in n_ or len(w)!=n_[w[0]] or '' in w:return 'bad command'
        c=w[0]
        if c=='open':
            if w[1] in b:return 'exists'
            b[w[1]]=0;return
        if not re.fullmatch('[0-9]+',w[-1]) or int(w[-1])==0:return 'bad amount'
        a=int(w[-1])
        for x in w[1:-1]:
            if x not in b:return 'no account '+x
        if c=='transfer' and w[1]==w[2]:return 'same account'
        if c!='deposit' and b[w[1]]<a:return 'insufficient'
        if c=='deposit':b[w[1]]+=a
        else:
            b[w[1]]-=a
            if c=='transfer':b[w[2]]+=a
    for i,l in enumerate(s.rstrip("\n").split("\n") if s.strip() else [],1):
        r=go(l)
        if r:o.append(f"line {i}: {r}")
    return "\n".join(o+[f"{k} {b[k]}" for k in sorted(b)]+[f"total {sum(b.values())}"])
def t6(s):
    R=[];r=[];f='';i=0;st=True;any_=False
    while i<len(s):
        c=s[i]
        if st and c=='"':
            i+=1;any_=True
            while True:
                if s[i]=='"':
                    if s[i+1:i+2]=='"':f+='"';i+=2;continue
                    i+=1;break
                f+=s[i];i+=1
            st=False;continue
        if c==',':r.append(f);f='';st=True;any_=True
        elif c=='\n':
            if any_:r.append(f);R.append(r)
            r=[];f='';st=True;any_=False
        else:f+=c;st=False;any_=True
        i+=1
    if any_:r.append(f);R.append(r)
    h=R[0];o=[]
    for n,x in enumerate(R[1:],1):
        o.append(f"record {n}")
        for j,k in enumerate(h):o.append(f"  {k}="+x[j].replace("\n","\\n") if j<len(x) else f"  {k} missing")
        if len(x)>len(h):o.append(f"  extra {len(x)-len(h)}")
    return "\n".join(o)
def gen(t):
    r=random.Random(t+"v1");C=r.choice;I=r.randint;o=[]
    if t=='t1':
        o=["3\nThe cat, the dog. A cat!\n","5\n","2\n12 34 -- !!\n","1\nit's IT'S don't\n"]
        for _ in range(16):o.append(f"{I(1,6)}\n"+"\n".join("".join(C(["ab","Ab","b","c","Dog","dog","x"," ",", ","-","3","'"]) for _ in range(I(0,30))) for _ in range(I(1,5)))+"\n")
    if t=='t2':
        o=["09:00-10:00\n10:00-11:00\n","","08:00-19:00\n","17:30-23:59\n00:00-09:10\n"]
        for _ in range(16):
            L=[]
            for _ in range(I(1,8)):
                a=I(0,1400);b=min(1439,a+I(1,200));L.append(f"{a//60:02}:{a%60:02}-{b//60:02}:{b%60:02}")
            o.append("\n".join(L)+"\n")
    if t=='t3':
        o=["1 + 2*3\n(1+2)*3\n-7/2\n2*-3\n--3\n","1 2\n1/0\n1/0 +\n(1\n)\n2 + a\n","10-4-3\n100/7/2\n-(2+3)*-2\n1/(3-3)\n+1\n"]
        def e(d):
            k=I(0,6)
            if d==0 or k<2:return str(I(0,20))
            if k==2:return "-"+e(d-1)
            if k==3:return "("+e(d-1)+")"
            return e(d-1)+C([""," "])+C("+-*/")+C([""," "])+e(d-1)
        for _ in range(17):
            L=[]
            for _ in range(8):
                x=e(3)
                if I(0,3)==0:
                    p=I(0,len(x)-1);x=x[:p]+C(["","(",")"," ","x","+","*"])+x[p+1:]
                L.append(x if x.strip() else "1")
            o.append("\n".join(L)+"\n")
    if t=='t4':
        o=["app: lib util\nlib: util\n","a: b\nb: a\nc: a\nd:\n","a: a\n","z:\ny: z z\nx:\n"]
        for _ in range(16):
            N=[C("abcdefgh")*I(1,2) for _ in range(9)];N=sorted(set(N),key=lambda _:r.random());L=[]
            for i,n in enumerate(N[:-2]):
                pool=N[i+1:] if I(0,3) else N
                L.append(" ".join([n+":"]+[C(pool) for _ in range(I(0,3))]))
            r.shuffle(L);o.append("\n".join(L)+"\n")
    if t=='t5':
        o=["open ann\nopen bob\ndeposit ann 10\ntransfer ann bob 4\nwithdraw bob 5\n","open a\nopen a\ndeposit a 0\ndeposit a -1\ndeposit a +1\ndeposit a 1x\ndeposit z 1\nfoo\nopen\n","open a\ntransfer a a 5\ntransfer q r 5\ntransfer a r 5\ntransfer a a x\n"]
        for _ in range(17):
            L=[]
            for _ in range(I(5,25)):
                A=lambda:C(["ann","bob","cy","dee"]);M=lambda:C(["1","5","20","007","0","-3","x","+4","1.5"]) if I(0,3)==0 else str(I(1,60))
                L.append(C([lambda:"open "+A(),lambda:"open "+A(),lambda:f"deposit {A()} {M()}",lambda:f"deposit {A()} {M()}",lambda:f"withdraw {A()} {M()}",lambda:f"transfer {A()} {A()} {M()}",lambda:C(["close ann","deposit ann","open a b","transfer ann bob"]) if I(0,2)==0 else "open "+A()])())
            o.append("\n".join(L)+"\n")
    if t=='t6':
        o=['a,b\n1,2\n','name,note\nann,"hi, ""you"""\nbob,"two\nlines"\n\ncy\n','a,b\n1,2,3,4\n,\n"",x\n','a\nx"y"\n"z"']
        for _ in range(16):
            h=["id","name","note"][:I(1,3)];L=[",".join(h)]
            for _ in range(I(1,6)):
                F=[]
                for _ in range(max(1,len(h)+C([0,0,0,-1,1,2]))):
                    v="".join(C(["a","b"," ",",",'"',"\n","é","1"]) for _ in range(I(0,5)))
                    F.append('"'+v.replace('"','""')+'"' if I(0,1) or any(c in v for c in ',\n"') else v)
                L.append(",".join(F))
                if I(0,5)==0:L.append("")
            o.append("\n".join(L)+C(["","\n"]))
    return o
