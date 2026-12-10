import csv, json, sys, statistics as st, collections as C, re
d=sys.argv[1]
mem=list(csv.reader(open(f'{d}/memory.csv')))
rows=[r for r in mem if r and r[0].isdigit()]
av=[int(r[3]) for r in rows]; used=[r[1] for r in rows]
print('mem samples',len(rows),'avail min',min(av),'max',max(av),'first',av[0],'last',av[-1],'median',st.median(av))
print('node used first/last',used[0],used[-1], 'min/max', min(used), max(used))
low=[(int(r[0])-int(rows[0][0]),int(r[3])) for r in rows if int(r[3])<1200]
print('samples below 1200:',len(low), low[:10])
R=list(csv.DictReader(open(f'{d}/requests.csv')))
print('requests',len(R), 'keys',list(R[0].keys()))
t=[float(r['t']) for r in R]; dur=max(t)-min(t)
print('span s',round(dur),'rate',round(len(R)/dur,2))
print('status',C.Counter(r['status'] for r in R).most_common())
ms=sorted(float(r['ms']) for r in R)
q=lambda p: ms[int(p*(len(ms)-1))]
print('latency ms p50 %.0f p90 %.0f p99 %.0f max %.0f'%(q(.5),q(.9),q(.99),ms[-1]))
svc=C.Counter(); bad=C.Counter()
for r in R:
  m=re.match(r'/api/v1/([a-z]+)',r['path']); s=m.group(1) if m else r['path']
  svc[s]+=1
  if r['status']!='200': bad[s]+=1
print('prefixes',len(svc))
for s,n in svc.most_common(): print(f'  {s:28s}{n:6d} non200 {bad[s]}')
# per 10-min windows
w=C.Counter(int((x-min(t))//600) for x in t); print('per 10 min',[w[i] for i in sorted(w)])
ws=C.Counter(int((float(r['t'])-min(t))//600) for r in R if r['status']!='200'); print('non200 per 10 min',[ws[i] for i in sorted(w)])
def pods(f):
  return {p['metadata']['name']:sum(c.get('restartCount',0) for c in p['status'].get('containerStatuses',[])) for p in json.load(open(f))['items']}
a,b=pods(f'{d}/pods-start.json'),pods(f'{d}/pods-end.json')
print('pods',len(a),len(b),'restarts during hour',{k:b[k]-a.get(k,0) for k in b if b[k]-a.get(k,0)})
print('pods missing/added',set(a)-set(b),set(b)-set(a))
def cpu(f):
  o={}
  for s in json.load(open(f))['stats']:
    n=s['attributes']['labels'].get('io.kubernetes.pod.name',s['attributes']['metadata']['name'])
    ns=s['attributes']['labels'].get('io.kubernetes.pod.namespace')
    if ns!='tt': continue
    c=s['attributes']['metadata']['name']
    if 'cpu' not in s: continue
    o[(n,c)]=(int(s['cpu']['usageCoreNanoSeconds']['value']), int(s['memory']['workingSetBytes']['value']))
  return o
A,B=cpu(f'{d}/stats-start.json'),cpu(f'{d}/stats-end.json')
D=sorted(((B[k][0]-A[k][0])/1e9,k,B[k][1]/2**20) for k in B if k in A)[::-1]
tot=sum(x[0] for x in D); print('tt cpu s over hour',round(tot))
for s,k,m in D: print(f'  {s:8.1f}s  {m:7.0f}MiB  {re.sub(r"-[a-z0-9]+-[a-z0-9]+$","",k[0])}/{k[1]}')
print('tt working set MiB total',round(sum(B[k][1] for k in B)/2**20))
