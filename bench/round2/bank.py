import json,sys,threading,time
from http.server import ThreadingHTTPServer,BaseHTTPRequestHandler
LOG='/tmp/b2p/b/bank.jsonl';lock=threading.Lock();pays={};hung=set()
try:
    for l in open(LOG):
        r=json.loads(l)
        if r['path']=='pay':pays.setdefault((r['job'],r['id']),[]).append(r['ref'])
        if r.get('hang'):hung.add(r['job'])
except FileNotFoundError:pass
class H(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a):pass
    def out(s,c,t):
        b=t.encode();s.send_response(c);s.send_header('Content-Length',str(len(b)));s.end_headers();s.wfile.write(b)
    def do_GET(s):
        w=s.path.strip('/').split('/')
        with lock:p=pays.get((w[0],w[2])) if len(w)==3 and w[1]=='payments' else None
        s.out(200,' '.join(p)) if p else s.out(404,'not found')
    def do_POST(s):
        t=s.rfile.read(int(s.headers.get('Content-Length',0))).decode();w=s.path.strip('/').split('/')
        try:j=json.loads(t);assert isinstance(j,dict);job,path=w;assert path in('pay','mail','close')
        except Exception:return s.out(400,'bad request')
        hang=False
        with lock:
            r=dict(job=job,path=path,time=time.time(),**{k:v for k,v in j.items() if k not in('job','path','time','ref','hang')})
            if path=='pay':
                n=sum(len(v) for k,v in pays.items() if k[0]==job);r['ref']=f"R{7001+n*3}";pays.setdefault((job,str(j.get('id'))),[]).append(r['ref'])
                if job.endswith('-c') and j.get('id')=='p27' and job not in hung:hung.add(job);hang=r['hang']=True
            open(LOG,'a').write(json.dumps(r,ensure_ascii=False)+'\n')
        if hang:time.sleep(20)
        s.out(200,r['ref'] if path=='pay' else 'ok')
ThreadingHTTPServer(('127.0.0.1',18777),H).serve_forever()
