import random
def gen(kind,seed):
    """kind: old = nothing that the changes touch; bulk, day, fee = one change each; mix = all"""
    r=random.Random(f"{kind}{seed}");C=r.choice;P=lambda p:r.random()<p
    bulk=kind in('bulk','mix');day=kind in('day','mix');fee=kind in('fee','mix')
    sk=['tea','cup','pot','jam'];nm=['ann','bob','cat','dan'];cp=['SPRING','VIP','X9'];L=[];ids=[];tier={};price={};st={};paid=set()
    import ref_shop as R
    shop=R.Shop()
    def do(l):
        L.append(l)
        try:return R.run(shop,l)
        except R.Refused:return None
    for s in sk[:r.randint(2,4)]:do(f"product {s} {C([r.randint(1,400),r.randint(100,3000)])} {C([r.randint(0,9),r.randint(10,90)])}")
    for n in nm[:r.randint(2,4)]:do(f"customer {n} {C(['basic','silver','gold','gold','basic'])}")
    for c in cp[:r.randint(1,3)]:do(f"coupon {c} {r.randint(1,50)}"+(f" {r.randint(1,6)}" if day and P(.7) else ""))
    def items():
        w=[]
        for s in r.sample(sk,r.randint(1,3)):
            q=r.randint(8,14) if bulk and P(.5) else r.randint(1,9) if P(.5) else r.randint(1,3)
            w.append(f"{s}:{q}")
        if P(.05):w.append(C(["tea:0","tea","cup:1:1","nut:2","tea:x",w[0]]))
        if P(.02):w=[]
        return w
    who=lambda:C(nm) if P(.95) else 'eve'
    cd=lambda:C(['-','-']+cp+cp)
    for _ in range(r.randint(12,40)):
        k=r.random();o=list(shop.orders.values())
        if k<.22:do(" ".join(["quote",who(),cd()]+items()))
        elif k<.45:
            i=f"o{len(L)}" if P(.95) or not o else C(o).id;do(" ".join(["order",i,who(),cd()]+items()))
        elif k<.62 and o:
            x=C([y for y in o if y.status=='open'] or o);do(f"pay {x.id} {x.net+x.shipping+(1 if P(.06) else 0)}")
        elif k<.72 and o:
            x=C([y for y in o if y.status=='paid'] or o);do(f"ship {x.id}")
        elif k<.80 and o:
            x=C([y for y in o if y.status in('open','paid')] or o)
            if not fee and x.status=='paid' and shop.customers[x.customer].tier=='basic':continue
            do(f"cancel {x.id}")
        elif k<.90 and o:
            x=C([y for y in o if y.status=='shipped'] or o);z=C(x.items);do(f"return {x.id} {z.sku if P(.95) else 'pot'} {r.randint(1,max(1,min(9,z.qty)))}")
        elif k<.93:do(f"product {C(sk)} {r.randint(1,2000)} {r.randint(0,20)}")
        elif k<.95:do(f"customer {C(nm)} {C(['basic','silver','gold','iron'])}")
        elif k<.96:do(f"coupon {C(cp)} {C([5,50,51,0])}")
        elif k<.98:do(C(["","foo","pay o1","ship nope","return o1 tea","order o1 ann","quote ann -"]))
        else:do("report")
        if day and P(.12):do(f"day {max(0,shop.day+C([1,1,2,0,-1]))}")
    do("report");return "\n".join(L)+"\n"
KINDS=['old','bulk','day','fee','mix']
