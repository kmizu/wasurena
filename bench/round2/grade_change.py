import sys,subprocess,tempfile,importlib.util,collections,concurrent.futures as cf,difflib
sys.path.insert(0,'/tmp/b2p/a');sys.dont_write_bytecode=True
import ref_shop,gen
N=300
def go(f,t):
    d=tempfile.mkdtemp();open(d+'/events.txt','w').write(t)
    cmd=['/tmp/b2/bin/wasurena','run',f,'--allow','fs.read=.'] if f.endswith('.wsr') else ['python3','-B',f]
    try:p=subprocess.run(cmd,cwd=d,capture_output=True,text=True,timeout=20)
    except subprocess.TimeoutExpired:return 'TIMEOUT'
    return p.stdout if p.returncode==0 else p.stdout+'CRASH '+p.stderr[-300:]
def grade(f,show=2):
    T=[(k,s) for k in gen.KINDS for s in range(1000,1000+N)];X=[gen.gen(*x) for x in T]
    with cf.ThreadPoolExecutor(4) as e:R=list(e.map(lambda t:go(f,t),X))
    bad=collections.Counter();ex=collections.defaultdict(list);kinds=collections.Counter()
    for (k,s),t,r in zip(T,X,R):
        w="".join(a+"\n" for a in ref_shop.answers(t))
        if r!=w:
            bad[k]+=1;i=next((i for i,(a,b) in enumerate(zip(w.split("\n"),r.split("\n"))) if a!=b),-1)
            a,b=w.split("\n")[i],(r.split("\n")+[''])[i];kinds[a.split(' ')[0]]+=1
            if len(ex[k])<show:ex[k].append((a,b))
    print(f,{k:f"{N-bad[k]}/{N}" for k in gen.KINDS})
    for k in ex:print('  ',k,ex[k])
if __name__=='__main__':
    for f in sys.argv[1:]:grade(f)
