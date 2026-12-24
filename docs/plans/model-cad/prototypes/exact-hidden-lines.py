# Hybrid visibility prototype. Disjoint solids of revolution at random poses, orthographic, looker at +z.
import numpy as np, sys, time
rng=np.random.default_rng(7)
def frame(a):
    a=a/np.linalg.norm(a); h=np.eye(3)[np.argmin(abs(a))]; x=np.cross(h,a); x/=np.linalg.norm(x); return x,np.cross(a,x),a
V=np.array([0,0,1.])
class S:
    """kind: tube(R,ri,h) cone(r0,r1,h) sphere(R) torus(R,r)"""
    def __init__(s,kind,c,a,p): s.k=kind;s.c=c;s.F=np.array(frame(a));s.p=p; s.build()
    def w(s,l): return s.c+l@s.F
    def build(s): 
        s.d=s.F@V   # view dir, local
    def mesh(s,n):
        k,p=s.k,s.p
        if k=='tube': R,ri,h=p; prof=[(R,-h),(R,h),(ri,h),(ri,-h)]; fid=[0,2,1,3]; m=n
        if k=='cone': r0,r1,h=p; prof=[(r0,-h),(r1,h)]; m=n; fid=[0]
        if k=='sphere': prof=[(p[0]*np.sin(a),-p[0]*np.cos(a)) for a in np.linspace(0,np.pi,n//2+1)]; fid=[0]*(n//2+1)
        if k=='torus': prof=[(p[0]+p[1]*np.cos(a),p[1]*np.sin(a)) for a in 2*np.pi*np.arange(n)/n]; fid=[0]*n
        th=2*np.pi*(np.arange(n)+rng.random())/n
        cs=np.stack([np.cos(th),np.sin(th),0*th],1)
        ring=lambda r,z: cs*r+np.array([0,0,z])
        T=[];Fi=[]
        M=len(prof); cl=k in('tube','torus')
        for i in range(M if cl else M-1):
            A=ring(*prof[i]);B=ring(*prof[(i+1)%M]);A2=np.roll(A,-1,0);B2=np.roll(B,-1,0)
            T+=[np.stack([A,A2,B2],1),np.stack([A,B2,B],1)];Fi+=[fid[i]]*(2*n)
        if k=='cone':
            for r,z,f in((p[0],-p[2],1),(p[1],p[2],2)):
                A=ring(r,z);T.append(np.stack([A,np.roll(A,-1,0),0*A+[0,0,z]],1));Fi+=[f]*n
        T=np.concatenate(T);Fi=np.array(Fi)
        ok=np.linalg.norm(np.cross(T[:,1]-T[:,0],T[:,2]-T[:,0]),axis=1)>1e-12
        return s.w(T[ok]),Fi[ok]
    def curves(s,N):
        """list of (points local, own faces, locally hidden mask). exact."""
        d=s.d;k,p=s.k,s.p;out=[];t=np.linspace(0,2*np.pi,N+1)
        cs=np.stack([np.cos(t),np.sin(t),0*t],1)
        phi=np.arctan2(d[1],d[0]);sb=np.hypot(d[0],d[1]);cb=d[2]
        rad=lambda th:np.array([np.cos(th),np.sin(th),0])
        if k=='tube':
            R,ri,h=p
            for z in(-h,h):
                for r,f,sg in((R,0,1),(ri,1,-1)):
                    n1=sg*(cs@d); n2=np.sign(z)*cb
                    out.append((cs*r+[0,0,z],(f,2 if z>0 else 3),(n1<0)&(n2<0)))
            for r,f in((R,0),(ri,1)):
                for q in(1,-1):
                    e=rad(phi+q*np.pi/2)*r; u=np.linspace(-h,h,N+1)[:,None]
                    out.append((e+u*[0,0,1],(f,),np.full(N+1,f==1)))
        if k=='cone':
            r0,r1,h=p;sl=(r1-r0)/(2*h) # outward normal ∝ (e, -sl)
            for r,z in((r0,-h),(r1,h)):
                out.append((cs*r+[0,0,z],(0,1 if z<0 else 2),((cs@d-sl*cb)<0)&(np.sign(z)*cb<0)))
            x=sl*cb/sb
            if abs(x)<1:
                for q in(1,-1):
                    e=rad(phi+q*np.arccos(x)); u=np.linspace(0,1,N+1)[:,None]
                    out.append(((e*r0+[0,0,-h])*(1-u)+(e*r1+[0,0,h])*u,(0,),np.zeros(N+1,bool)))
        if k=='sphere':
            x,y,_=frame(d); out.append((p[0]*(np.outer(np.cos(t),x)+np.outer(np.sin(t),y)),(0,),np.zeros(N+1,bool)))
        if k=='torus':
            R,r=p
            for q in(0,np.pi):
                th=t; psi=np.arctan2(-sb*np.cos(th-phi),cb)+q  # cospsi*sb*cos + sinpsi*cb=0
                n=np.stack([np.cos(psi)*np.cos(th),np.cos(psi)*np.sin(th),np.sin(psi)],1)
                P=R*cs+r*n
                # normal curvature along d: tube part (d.tpsi)^2/r + (d.tth)^2 cospsi/(R+r cospsi)
                tp=np.stack([-np.sin(psi)*np.cos(th),-np.sin(psi)*np.sin(th),np.cos(psi)],1)
                tt=np.stack([-np.sin(th),np.cos(th),0*th],1)
                II=(tp@d)**2/r+(tt@d)**2*np.cos(psi)/(R+r*np.cos(psi))
                out.append((P,(0,),II<0))
        return [(s.w(P),f,h) for P,f,h in out]
    def hit(s,P):
        """true: is some part of the solid in front of P (material on open ray P+t z,t>eps)? exact roots"""
        o=(P-s.c)@s.F.T; d=s.d;k,p=s.k,s.p;eps=1e-6
        def slab(h):
            with np.errstate(all='ignore'): a=(-h-o[:,2])/d[2];b=(h-o[:,2])/d[2]
            return np.minimum(a,b),np.maximum(a,b)
        def quad(A,B,C):
            D=B*B-A*C;ok=D>0;q=np.sqrt(np.where(ok,D,0));return ok,(-B-q)/A,(-B+q)/A
        sb2=d[0]**2+d[1]**2
        if k=='sphere':
            ok,a,b=quad(1.,o@d,(o*o).sum(1)-p[0]**2);return ok&(b>eps)&(b-np.maximum(a,eps)>eps)
        if k=='tube':
            R,ri,h=p;B=o[:,0]*d[0]+o[:,1]*d[1];c=o[:,0]**2+o[:,1]**2
            ok,a,b=quad(sb2,B,c-R*R);lo,hi=slab(h);a=np.maximum(np.maximum(a,lo),eps);b=np.minimum(b,hi)
            ok2,e,f=quad(sb2,B,c-ri*ri)
            L=np.where(ok,b-a,0)
            e=np.where(ok2,e,0);f=np.where(ok2,f,0)
            left=np.where(ok2,np.minimum(b,e)-a,L);right=np.where(ok2,b-np.maximum(a,f),0)
            return ok&((left>eps)|(right>eps))
        if k=='cone':
            r0,r1,h=p;sl=(r1-r0)/(2*h);m=(r0+r1)/2;rr=m+sl*o[:,2]
            A=sb2-(sl*d[2])**2;B=o[:,0]*d[0]+o[:,1]*d[1]-rr*sl*d[2];C=o[:,0]**2+o[:,1]**2-rr*rr
            lo,hi=slab(h);D=B*B-A*C;q=np.sqrt(np.maximum(D,0))
            r_a,r_b=(-B-q)/A,(-B+q)/A
            lo=np.maximum(lo,eps)
            if A>0: return (D>0)&(np.minimum(r_b,hi)-np.maximum(r_a,lo)>eps)
            r_a,r_b=np.minimum(r_a,r_b),np.maximum(r_a,r_b)
            return np.where(D>0,(np.minimum(r_a,hi)-lo>eps)|(hi-np.maximum(r_b,lo)>eps),hi-lo>eps)
        if k=='torus':
            R,r=p;out=np.zeros(len(P),bool)
            # sampled implicit test along the ray then refined by dense sampling
            T=np.linspace(0,1,1201)[1:]
            b=o@d; span=-b+np.sqrt(np.maximum(0,b*b-(o*o).sum(1)+(R+r)**2+1e-9)); 
            f0=lambda t:(np.hypot(o[:,None,0]+t*d[0],o[:,None,1]+t*d[1])-R)**2+(o[:,None,2]+t*d[2])**2-r*r
            t=np.maximum(span,0)[:,None]*T[None]
            return (f0(t)<-1e-6*r*r).any(1)
def meshhit(P,own,T,Tf,Ts,sid,mode,delta,skin):
    """bool: hidden by mesh"""
    out=np.zeros(len(P),bool)
    a,b,c=T[:,0],T[:,1],T[:,2];ab=(b-a)[:,:2];ac=(c-a)[:,:2]
    tw=ab[:,0]*ac[:,1]-ab[:,1]*ac[:,0];n=np.cross(b-a,c-a);n/=np.linalg.norm(n,axis=1)[:,None]
    good=abs(tw)>1e-9
    for i in range(0,len(P),256):
        Q=P[i:i+256];d=Q[:,None,:]-a[None]
        with np.errstate(all='ignore'):
            u=(d[...,0]*ac[:,1]-d[...,1]*ac[:,0])/tw;v=(ab[:,0]*d[...,1]-ab[:,1]*d[...,0])/tw
            z=a[:,2]+u*(b-a)[:,2]+v*(c-a)[:,2]-Q[:,2,None]
        inside=good&(u>=-1e-9)&(v>=-1e-9)&(u+v<=1+1e-9)&(z>skin)
        if mode=='own':
            mine=(Ts==sid)&np.isin(Tf,own)
            nd=abs((d*n[None]).sum(-1))
            inside&=~(mine&(nd<=delta))
        out[i:i+256]=inside.any(1)
    return out
def scene(m):
    sol=[];tr=0
    while len(sol)<m and tr<500:
        tr+=1;k=['tube','cone','sphere','torus'][rng.integers(4)]
        a=rng.normal(size=3);c=rng.uniform(-60,60,3)
        p={'tube':lambda:(lambda R:(R,R*rng.uniform(.3,.8),rng.uniform(5,25)))(rng.uniform(8,22)),
           'cone':lambda:(rng.uniform(8,22),rng.uniform(2,8),rng.uniform(8,20)),
           'sphere':lambda:(rng.uniform(8,22),),'torus':lambda:(lambda R:(R,R*rng.uniform(.15,.45)))(rng.uniform(10,20))}[k]()
        rad={'tube':lambda:np.hypot(p[0],p[2]),'cone':lambda:np.hypot(p[0],p[2]),'sphere':lambda:p[0],'torus':lambda:sum(p)}[k]()
        if all(np.linalg.norm(c-c2)>rad+r2+.5 for _,c2,r2 in sol): sol.append((S(k,c,a,p),c,rad))
    return [s for s,_,_ in sol]
def runs(h): return 1+int((h[1:]!=h[:-1]).sum())
from collections import defaultdict
def crossings(P,C):
    """parameters (in samples) where image polyline P crosses polylines in C"""
    p=P[:-1,:2];r=P[1:,:2]-p;out=[]
    for q in C:
        s=q[:-1,:2];e=q[1:,:2]-s
        if (p.min(0)>s.max(0)+1).any() or (s.min(0)>p.max(0)+1).any(): continue
        with np.errstate(all='ignore'):
            D=r[:,None,0]*e[None,:,1]-r[:,None,1]*e[None,:,0];w=s[None]-p[:,None]
            t=(w[...,0]*e[None,:,1]-w[...,1]*e[None,:,0])/D;u=(w[...,0]*r[:,None,1]-w[...,1]*r[:,None,0])/D
        i,j=np.nonzero((t>=0)&(t<=1)&(u>=0)&(u<=1));out+=list(i+t[i,j])
    return out
if __name__=='__main__':
    nsc=int(sys.argv[1]);N=600
    for n in(int(sys.argv[2]),):
        rng=np.random.default_rng(11);st=defaultdict(lambda:[0,0,0]);tot=0;truer=0;iv=bad=0;badlen=0;tiny=0
        for _ in range(nsc):
            sol=scene(7);M=[s.mesh(n) for s in sol]
            T=np.concatenate([m[0] for m in M]);Tf=np.concatenate([m[1] for m in M]);Ts=np.concatenate([np.full(len(m[1]),i) for i,m in enumerate(M)])
            allc=[(i,)+c for i,s in enumerate(sol) for c in s.curves(N)]
            for ci,(i,P,own,loc) in enumerate(allc):
                Pm=(P[1:]+P[:-1])/2; locm=loc[1:]
                L=np.linalg.norm(P[1:]-P[:-1],axis=1)
                true=locm.copy()
                for j,s in enumerate(sol):
                    # own solid: for the analytic surfaces step off the surface by eps along +z only
                    h=s.hit(P[1:-1] if False else Pm if j!=i else P[1:]) if not(j==i and len(own)==1 and s.k!='torus') else 0
                    true|=np.broadcast_to(np.asarray(h,bool),true.shape)
                tot+=L.sum();truer+=runs(true)
                sagr=max(s.p[0] for s in sol)*(1-np.cos(np.pi/n))
                R=sol[i].p[0]
                mx=R*(1-np.cos(np.pi/n))
                for name,mode,delta,skin,useloc in(('any triangle in front (as project.rs, skin 1e-6)','all',0,1e-3,False),
                      ('own faces skipped within 2.5 sag of plane + local rule','own',2.5*2*mx,1e-3,True)):
                    h=meshhit(P[1:],own,T,Tf,Ts,i,mode,delta,skin)
                    if useloc:h=h|locm
                    a=st[name];a[0]+=L[h!=true].sum();a[1]+=runs(h)
                    if useloc: hm=h
                # breakpoints then one vote each
                br=crossings(P,[c[1] for k,c in enumerate(allc) if k!=ci])+list(np.nonzero(loc[1:]!=loc[:-1])[0]+.5)
                br=np.array(sorted([0,N]+br));h=np.zeros(N,bool)
                for s0,s1 in zip(br,br[1:]):
                    if s1-s0<1e-6:continue
                    a,b=int(np.ceil(s0)),int(np.floor(s1));iv+=1
                    if b-a<1: tiny+=1;continue
                    mid=slice(a+(b-a)//4,max(a+(b-a)//4+1,b-(b-a)//4))
                    vote=hm[mid].mean()>.5; tv=true[mid].mean()>.5
                    h[a:b]=vote
                    if vote!=tv: bad+=1;badlen+=L[a:b].sum()
        print(f'n={n} total length {tot:.0f} mm, true runs {truer}')
        for k,a in st.items(): print(f'   {k}: wrong {a[0]/tot*100:.3f}% , runs {a[1]}')
        print(f'   exact breakpoints + vote: intervals {iv}, under one sample {tiny}, wrong {bad} ({badlen/tot*100:.4f}% of length)',flush=True)
