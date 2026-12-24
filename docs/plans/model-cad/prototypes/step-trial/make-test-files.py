# hand-made STEP: boxes/cylinders in assemblies, with chosen units and faults
class W:
    def __init__(s): s.n=0; s.l=[]
    def a(s,t): s.n+=1; s.l.append(f"#{s.n}={t};"); return f"#{s.n}"
    def pt(s,p): return s.a("CARTESIAN_POINT('',(%s))"%",".join(repr(float(x)) for x in p))
    def di(s,p): return s.a("DIRECTION('',(%s))"%",".join(repr(float(x)) for x in p))
    def ax(s,o,z,x): return s.a(f"AXIS2_PLACEMENT_3D('',{s.pt(o)},{s.di(z)},{s.di(x)})")
    def ctx(s,unit,ang='rad'):
        if unit is None:
            return s.a("(GEOMETRIC_REPRESENTATION_CONTEXT(3) REPRESENTATION_CONTEXT('',''))")
        if unit=='inch':
            m=s.a("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))"); w=s.a(f"LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),{m})"); e=s.a("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)")
            u=s.a(f"(CONVERSION_BASED_UNIT('INCH',{w}) LENGTH_UNIT() NAMED_UNIT({e}))")
        else: u=s.a("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(%s,.METRE.))"%{'mm':'.MILLI.','m':'$'}[unit])
        r=s.a("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))")
        if ang=='deg':
            w=s.a(f"PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.0174532925199433),{r})"); e=s.a("DIMENSIONAL_EXPONENTS(0.,0.,0.,0.,0.,0.,0.)")
            r=s.a(f"(CONVERSION_BASED_UNIT('DEGREE',{w}) NAMED_UNIT({e}) PLANE_ANGLE_UNIT())")
        so=s.a("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())")
        return s.a(f"(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT(({u},{r},{so})) REPRESENTATION_CONTEXT('',''))")
    def box(s,a,o=(0,0,0),fault=None):
        V=[(x,y,z) for z in(0,1) for y in(0,1) for x in(0,1)]; P=[tuple(o[i]+a*v[i] for i in range(3)) for v in V]
        vx=[s.a(f"VERTEX_POINT('',{s.pt(p)})") for p in P]; ed={}
        def edge(i,j):
            k=(min(i,j),max(i,j))
            if k not in ed:
                d=[P[k[1]][q]-P[k[0]][q] for q in range(3)]; L=sum(abs(q) for q in d)
                c=s.a(f"LINE('',{s.pt(P[k[0]])},{s.a(f'VECTOR({chr(39)*2},{s.di([q/L for q in d])},1.)')})")
                if fault=='badcurve' and not ed: c='#999999'
                ed[k]=s.a(f"EDGE_CURVE('',{vx[k[0]]},{vx[k[1]]},{c},.T.)")
            return s.a(f"ORIENTED_EDGE('',*,*,{ed[k]},{'.T.' if (i,j)==k else '.F.'})")
        F=[((0,2,3,1),(0,0,-1)),((4,5,7,6),(0,0,1)),((0,1,5,4),(0,-1,0)),((2,6,7,3),(0,1,0)),((0,4,6,2),(-1,0,0)),((1,3,7,5),(1,0,0))]; fs=[]
        for n,(q,nn) in enumerate(F):
            lp=s.a("EDGE_LOOP('',(%s))"%",".join(edge(q[i],q[(i+1)%4]) for i in range(4))); b=s.a(f"FACE_OUTER_BOUND('',{lp},.T.)")
            x=[P[q[1]][i]-P[q[0]][i] for i in range(3)]; L=sum(abs(t) for t in x); pl=s.a(f"PLANE('',{s.ax(P[q[0]],nn,[t/L for t in x])})")
            if n==1:
                if fault=='dangling': pl='#999999'
                if fault=='unknown': pl=s.a(f"MYSTERY_SURFACE('',{s.pt(P[0])})")
                if fault=='offset': pl=s.a(f"OFFSET_SURFACE('',{pl},0.,.F.)")
            fs.append(s.a(f"ADVANCED_FACE('',({'' if fault=='nobounds' and n==1 else b}),{pl},.T.)"))
        return s.a(f"MANIFOLD_SOLID_BREP('',{s.a('CLOSED_SHELL('+chr(39)*2+',('+','.join(fs)+'))')})")
def build(name,parts,top='mm',topang='rad'):
    w=W(); ac=w.a("APPLICATION_CONTEXT('automotive design')"); w.a(f"APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,{ac})")
    pc=w.a(f"PRODUCT_CONTEXT('',{ac},'mechanical')"); dc=w.a(f"PRODUCT_DEFINITION_CONTEXT('part definition',{ac},'design')")
    def prod(n):
        p=w.a(f"PRODUCT('{n}','{n}','',({pc}))"); return w.a(f"PRODUCT_DEFINITION('design','',{w.a(f'PRODUCT_DEFINITION_FORMATION({chr(39)*2},{chr(39)*2},{p})')},{dc})")
    def shape(pd,rep): w.a(f"SHAPE_DEFINITION_REPRESENTATION({w.a(f'PRODUCT_DEFINITION_SHAPE({chr(39)*2},{chr(39)*2},{pd})')},{rep})")
    A=None; tc=w.ctx(top,topang); org=w.ax((0,0,0),(0,0,1),(1,0,0)); places=[]; subs=[]
    for i,(unit,size,off,fault) in enumerate(parts):
        c=w.ctx(unit); o=w.ax((0,0,0),(0,0,1),(1,0,0)); b=w.box(size,fault=fault); rep=w.a(f"ADVANCED_BREP_SHAPE_REPRESENTATION('',({o},{b}),{c})"); pd=prod(f"part{i}"); shape(pd,rep)
        pl=w.ax(off,(0,0,1),(1,0,0)); places.append(pl); subs.append((pd,rep,o,pl))
    ap=prod('asm'); ar=w.a(f"SHAPE_REPRESENTATION('',({','.join([org]+places)}),{tc})"); shape(ap,ar)
    for i,(pd,rep,o,pl) in enumerate(subs):
        na=w.a(f"NEXT_ASSEMBLY_USAGE_OCCURRENCE('{i}','{i}','',{ap},{pd},$)"); ps=w.a(f"PRODUCT_DEFINITION_SHAPE('','',{na})")
        it=w.a(f"ITEM_DEFINED_TRANSFORMATION('','',{o},{pl})"); rr=w.a(f"(REPRESENTATION_RELATIONSHIP('','',{rep},{ar}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION({it}) SHAPE_REPRESENTATION_RELATIONSHIP())")
        w.a(f"CONTEXT_DEPENDENT_SHAPE_REPRESENTATION({rr},{ps})")
    open(f"/tmp/steptrial/made/{name}.stp","w").write("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','2026-01-01T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n"+"\n".join(w.l)+"\nENDSEC;\nEND-ISO-10303-21;\n")
# each box is 25.4 mm: true volume of a pair is 2*25.4^3 = 32774.128
build('good_mm',[('mm',25.4,(0,0,0),None),('mm',25.4,(100,0,0),None)])
build('all_inch',[('inch',1,(0,0,0),None),('inch',1,(4,0,0),None)],'inch')
build('mixed_inch_first',[('inch',1,(0,0,0),None),('mm',25.4,(100,0,0),None)],'mm')
build('mixed_top_inch',[('mm',25.4,(0,0,0),None),('inch',1,(4,0,0),None)],'inch')
build('mixed_angle',[('mm',25.4,(0,0,0),None),('mm',25.4,(100,0,0),None)],'mm','deg')
build('no_unit',[(None,25.4,(0,0,0),None),(None,25.4,(100,0,0),None)],None)
for f in('dangling','unknown','offset','badcurve','nobounds'): build('bad_'+f,[('mm',25.4,(0,0,0),None),('mm',25.4,(100,0,0),f)])
