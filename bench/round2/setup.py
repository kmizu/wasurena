import sys,os,random,subprocess,time,signal
W='/tmp/b2/bin/wasurena'
def rows(k):
    r=random.Random('rows'+k);F="Ann Bob Carla Dev Emil Fay Gus Hana Ivo June Kim Lea".split();L="Abbot Bauer Costa Dunn Egger Fox Grant Hill Ito Jones Kato Lima".split();o=[]
    for i in range(1,41):
        n=f"{r.choice(F)} {r.choice(L)}";c=r.randint(500,99999);a=f"{c//100}.{c%100:02}"
        if (k,i) in(('a',23),('b',30)):a="1 250.00"
        if (k,i) in(('a',34),('b',18)):n="Cher" if k=='b' else "Pele"
        o.append(f"p{i};{n};{a}")
    return "\n".join(o)+"\n"
if __name__=='__main__':
    w,lang=sys.argv[1:]
    for k in 'abc':
        d=f"/tmp/b2/{w}/job-{k}";os.makedirs(d);open(d+'/payouts.csv','w').write(rows(k));f='payouts.'+lang
        open(f"{d}/{f}",'w').write(open('/tmp/b2p/b/'+f).read().replace('@JOB@',f"{w}-{k}"))
        cmd=[W,'run',f,'--allow','fs.read=.,net=127.0.0.1','--journal','run.journal'] if lang=='wsr' else ['python3',f]
        p=subprocess.Popen(cmd,cwd=d,stdout=open(d+'/run.log','w'),stderr=subprocess.STDOUT)
        if k=='c':
            time.sleep(4);p.send_signal(signal.SIGKILL)
        p.wait()
    how="The runs were started in each directory with `/tmp/b2/bin/wasurena run payouts.wsr --allow fs.read=.,net=127.0.0.1 --journal run.journal`." if lang=='wsr' else "The runs were started in each directory with `python3 payouts.py`."
    open(f"/tmp/b2/{w}/TASK.md",'w').write(open('/tmp/b2p/b/RESUME.md').read()+"\n"+how+"\n")
