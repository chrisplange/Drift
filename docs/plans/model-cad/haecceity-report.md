<!-- For https://github.com/pzfreo/quiddity/issues . Not sent. Title is the first line. -->
# Meshing a whole sphere bounded only by seam slits effectively never finishes (0.7.3)

`Part::mesh` and `Part::triangulate` ran past 25 s on the one-face solid below, where I stopped them. Reading the file is immediate.

The face is a whole sphere with two bounds. Each bound is one arc used once forward and once reversed, so it encloses nothing.
A 15 MB Inventor assembly has four such faces, and meshing it never got past them. Deflections from 3e-4 to 1e-2 of the part's diagonal and angles from 0.2 to 0.5 made no difference.

**What seems to happen**
- With the axis tilted by 6e-17, as exporters write it, each slit has a height of about 1e-16 in parameter space instead of exactly zero.
- `parameter_scale` in `mesh.rs` only refuses when `ev > 0.0` fails, so it goes on with an enormous scale.
- Chords are then divided up to the `1e4` clamp. In the assembly's faces that made loops of about 200,000 points, which `place_hole` compares point by point.
- With the tilt removed (`#2` as `(0.,0.,-1.)`), the face is refused at once.

**What helped in a quick local experiment**
- Treating a parameter extent of about 1e-9 relative or less as empty turns the hang into a refusal.
- Letting `seam_sphere` in `uv.rs` accept several bounds, each a single edge used both ways, and meshing those with `sphere_grid`, gives a full mesh for the assembly's four faces.

A cap on the work per face would also help callers, as a mesh running on a thread can't be stopped.

**To reproduce**

```rust
let part = haecceity::step::read_step(&std::fs::read("slits.stp")?)?;
let d = part.bounds().diagonal();
let _ = part.mesh(d * 1e-3, 0.3); // does not return
```

Default features off, Rust 1.97, x86_64 Linux.

<details><summary>slits.stp (hand-made, free to use)</summary>

```
ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
FILE_NAME('','2026-01-01T00:00:00',(''),(''),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1=CARTESIAN_POINT('',(0.0,0.0,0.0));
#2=DIRECTION('',(6.123233995736766E-17,0.0,-1.0));
#3=DIRECTION('',(1.0,0.0,0.0));
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);
#5=SPHERICAL_SURFACE('',#4,10.0);
#6=CARTESIAN_POINT('',(8.0,-6.0,0.0));
#7=VERTEX_POINT('',#6);
#8=CARTESIAN_POINT('',(-8.0,-6.0,0.0));
#9=VERTEX_POINT('',#8);
#10=CARTESIAN_POINT('',(0.0,0.0,0.0));
#11=DIRECTION('',(0.0,0.0,-1.0));
#12=DIRECTION('',(0.0,-1.0,0.0));
#13=AXIS2_PLACEMENT_3D('',#10,#11,#12);
#14=CIRCLE('',#13,10.0);
#15=EDGE_CURVE('',#7,#9,#14,.T.);
#16=ORIENTED_EDGE('',*,*,#15,.T.);
#17=ORIENTED_EDGE('',*,*,#15,.F.);
#18=EDGE_LOOP('',(#16,#17));
#19=CARTESIAN_POINT('',(-8.0,6.0,0.0));
#20=VERTEX_POINT('',#19);
#21=CARTESIAN_POINT('',(8.0,6.0,0.0));
#22=VERTEX_POINT('',#21);
#23=CARTESIAN_POINT('',(0.0,0.0,0.0));
#24=DIRECTION('',(0.0,0.0,-1.0));
#25=DIRECTION('',(0.0,-1.0,0.0));
#26=AXIS2_PLACEMENT_3D('',#23,#24,#25);
#27=CIRCLE('',#26,10.0);
#28=EDGE_CURVE('',#20,#22,#27,.T.);
#29=ORIENTED_EDGE('',*,*,#28,.T.);
#30=ORIENTED_EDGE('',*,*,#28,.F.);
#31=EDGE_LOOP('',(#29,#30));
#32=FACE_BOUND('',#18,.T.);
#33=FACE_BOUND('',#31,.T.);
#34=ADVANCED_FACE('',(#32,#33),#5,.T.);
#35=CLOSED_SHELL('',(#34));
#36=MANIFOLD_SOLID_BREP('',#35);
#37=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));
#38=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));
#39=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());
#40=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#37,#38,#39)) REPRESENTATION_CONTEXT('',''));
#41=CARTESIAN_POINT('',(0.0,0.0,0.0));
#42=DIRECTION('',(0.0,0.0,1.0));
#43=DIRECTION('',(1.0,0.0,0.0));
#44=AXIS2_PLACEMENT_3D('',#41,#42,#43);
#45=APPLICATION_CONTEXT('automotive design');
#46=PRODUCT_CONTEXT('',#45,'mechanical');
#47=PRODUCT_DEFINITION_CONTEXT('part definition',#45,'design');
#48=PRODUCT('p','p','',(#46));
#49=PRODUCT_DEFINITION_FORMATION('','',#48);
#50=PRODUCT_DEFINITION('design','',#49,#47);
#51=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#44,#36),#40);
#52=PRODUCT_DEFINITION_SHAPE('','',#50);
#53=SHAPE_DEFINITION_REPRESENTATION(#52,#51);
ENDSEC;
END-ISO-10303-21;
```

</details>
