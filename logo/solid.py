"""Draws solid-*.svg, needs shapely. The solid turns: I from above -> Z from the front -> C from the right -> corner view. Cells of a grid are painted far to near, an order that holds for every view between those."""
import math
from shapely.geometry import Polygon as P,box
from shapely.ops import unary_union as U
t,w,s=24,36,28; e=1e-6
diag=P([(0,t),(w,t),(100,100-t),(100-w,100-t)]); Zx=U([diag,box(0,0,100,t),box(0,100-t,100,100)])
xs=[0,50-s/2,50+s/2,100]; ys=[0,t,100-t,100]; zs=[0,t,100-t,100]
I=lambda i,j:j!=1 or i==1
C=lambda j,k:j==0 or k!=1
def cell(i,j,k): # its profile in (x,z), or None
    if not(0<=i<3 and 0<=j<3 and 0<=k<3) or not(I(i,j) and C(j,k)): return None
    p=Zx.intersection(box(xs[i],zs[k],xs[i+1],zs[k+1])); return U(polys(p)) if polys(p) else None
polys=lambda g:[p for p in getattr(g,'geoms',[g]) if p.geom_type=='Polygon' and p.area>1e-3]
F=[]
for k in range(3):  # Layers outermost, or the diagonal's outline shows on the I.
    for i in range(3):
        for j in (2,1,0):
            p=cell(i,j,k)
            if p is None: continue
            c=list(p.exterior.coords); area=sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(c,c[1:])); c=c if area>0 else c[::-1]; y0,y1=ys[j],ys[j+1]; side=[]
            for (a,b),(a1,b1) in zip(c,c[1:]):
                nx,nz=b1-b,a-a1; L=math.hypot(nx,nz); nx/=L; nz/=L
                if nx<=e and nz<=e: continue                       # never faces us
                kind='right' if abs(nz)<e else 'top' if abs(nx)<e else 'slant'; spans=[((a,b),(a1,b1))]
                if kind in('right','top'):                          # drop what a neighbour covers
                    q=cell(i+1,j,k) if kind=='right' else cell(i,j,k+1); ax=1 if kind=='right' else 0; lo,hi=sorted(((a,b)[ax],(a1,b1)[ax])); at=(a,b)[1-ax]
                    if q is not None and abs(at-(xs[i+1] if ax else zs[k+1]))<e:
                        v=[pt[ax] for g in polys(q) for pt in g.exterior.coords if abs(pt[1-ax]-at)<e]; 
                        if len(v)>1:
                            f=lambda u:(at,u) if ax else (u,at); spans=[(f(x),f(y)) for x,y in ((lo,max(lo,min(v))),(min(hi,max(v)),hi)) if y-x>1e-3]
                for u,v in spans: side.append((kind,[(u[0],y0,u[1]),(v[0],y0,v[1]),(v[0],y1,v[1]),(u[0],y1,u[1])]))
            q=cell(i,j-1,k); front=polys(p.difference(q.buffer(1e-6)) if q is not None else p)
            order=['slant','top','right']; side.sort(key=lambda f:order.index(f[0])); F+=side+[('left',[(a,y0,b) for a,b in f.exterior.coords[:-1]]) for f in front]
ISO=(45,math.degrees(math.atan(1/math.sqrt(2)))); VI,VZ,VC=(0,90),(0,0),(90,0)
# Each turn starts fast and settles. Letters are 1.42 times as large as the corner view; between two of them the solid steps back to stay in the frame.
def path(hold=.7,move=.8,n=16):  # Time, azimuth, elevation, scale.
    K=[(0,*ISO,1)]; T=0; seq=[ISO,VI,VZ,VC,ISO]
    for a,b in zip(seq,seq[1:]):
        T+=hold+.5*(a==ISO); K.append((T,*a,1 if a==ISO else 1.42))
        for m in range(1,n+1):
            x=m/n; u=1-(1-x)**5-5*x*(1-x)**4; c=u if a==ISO else 1-u
            K.append((T+move*x,*(p+(q-p)*u for p,q in zip(a,b)),1+.42*c**3 if ISO in(a,b) else 1.42-.2*math.sin(math.pi*u)**2))
        T+=move
    return K
def proj(p,az,el,k):
    x,y,z=(c-50 for c in p); a,b=math.radians(az),math.radians(el); r=x*math.cos(a)+y*math.sin(a); d=-x*math.sin(a)+y*math.cos(a); return k*r,-k*(z*math.cos(b)+d*math.sin(b))
mix=lambda a,b,u:'#'+''.join(f'{round(int(a[i:i+2],16)*(1-u)+int(b[i:i+2],16)*u):02x}' for i in(1,3,5))
def fills(az,el,c):
    a,b=math.radians(az),math.radians(el); f=math.sin(a)*math.cos(b); u=min(1,max(0,(f-.577)/(1-.577)))
    tilt=((100-2*t)*f-(100-w)*math.sin(b))/math.hypot(100-w,100-2*t)                               # above 0 the diagonal shows its lower side
    k=dict(top=c['top'],left=c['left'],right=mix(c['right'],c['top'],u),slant=mix(c['slant'],c['top'],u) if tilt>0 else c['slope'])
    face=dict(top=math.sin(b),left=math.cos(a)*math.cos(b),right=f,slant=abs(tilt)); m=max(face,key=face.get)      # an edge-on face takes the colour in front, or it shows as a hairline
    return k|{n:k[m] for n,v in face.items() if v<.03}
DARK=dict(top='#3d9bff',left='#ffffff',right='#1450a3',slant='#0d2f63',slope='#a3d0ff'); LIGHT=dict(top='#2f8ff5',left='#141c26',right='#1450a3',slant='#0a2850',slope='#8cc4ff')
def svg(c,h=240):
    K=path(); T=K[-1][0]; kt=';'.join(f'{k[0]/T:.4f}'.rstrip('0').rstrip('.') for k in K); cols=[fills(az,el,c) for _,az,el,_ in K]; o=f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="-92 -92 184 184" width="{h}" height="{h}" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"><style>.s{{display:none}}@media(prefers-reduced-motion:reduce){{.s{{display:inline}}.a{{display:none}}}}</style><g class="a">'; still=''
    n=lambda v:f'{v:.1f}'.removesuffix('.0').replace('-0.','-.').replace('-.0','0') if abs(v)>.05 else '0'
    for kind,pts in F:
        d=['M'+' '.join(f'{n(a)} {n(b)}' for a,b in (proj(p,az,el,k) for p in pts))+'z' for _,az,el,k in K]; f=[k[kind] for k in cols]; an=lambda at,v:f'<animate attributeName="{at}" dur="{T:.2f}s" repeatCount="indefinite" keyTimes="{kt}" values="{";".join(v)}"/>'
        o+=f'<path color="{f[0]}" d="{d[0]}">'+an('d',d)+(an('color',f) if len(set(f))>1 else '')+'</path>'; still+=f'<path color="{f[0]}" d="{d[0]}"/>'
    return o+f'</g><g class="s">{still}</g></svg>\n'
if __name__=='__main__':
    for n,c in(('dark',DARK),('light',LIGHT)): x=svg(c); open(f'solid-{n}.svg','w').write(x); print(n,len(F),'faces',len(x)//1024,'KB')
