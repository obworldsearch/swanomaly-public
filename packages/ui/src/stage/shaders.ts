// The shaders of the stage engine (WebGL 2). Hand-written: no 3D library is shipped, and nothing is loaded from a third party.

export const NOISE = `float h1(vec3 p){p=fract(p*.3183099+.1);p*=17.;return fract(p.x*p.y*p.z*(p.x+p.y+p.z));}
float ns(vec3 x){vec3 i=floor(x),f=fract(x);f=f*f*(3.-2.*f);return mix(mix(mix(h1(i),h1(i+vec3(1,0,0)),f.x),mix(h1(i+vec3(0,1,0)),h1(i+vec3(1,1,0)),f.x),f.y),mix(mix(h1(i+vec3(0,0,1)),h1(i+vec3(1,0,1)),f.x),mix(h1(i+vec3(0,1,1)),h1(i+vec3(1,1,1)),f.x),f.y),f.z);}
float hs(float n){return fract(sin(n*127.1)*43758.5453);}\n`;

export const DISC = `in vec4 v;out vec4 o;void main(){float d=length(gl_PointCoord-.5);float a=smoothstep(.5,.12,d);if(a<.01)discard;o=vec4(v.rgb,v.a*a);}`;

/** Particles that take one shape after another. */
export const MORPH_VS = NOISE + `in vec3 a,b;in vec4 ca,cb;in vec3 s;uniform mat4 VP;uniform float t,T,PX,A,W;out vec4 v;
void main(){float d=s.z*.45;float e=clamp((t-d)/.55,0.,1.);e=e*e*(3.-2.*e);vec3 p=mix(a,b,e);float k=sin(e*3.14159);
vec3 q=vec3(ns(p*1.3+s.z*9.),ns(p*1.3+20.+s.z*5.),ns(p*1.3+40.))-.5;p+=q*k*2.6;
p+=(vec3(ns(p*.9+T*.08),ns(p*.9+7.+T*.08),ns(p*.9+13.-T*.08))-.5)*.05;
p.y+=W*.07*sin(length(p.xz)*7.-T*1.7)*smoothstep(3.2,.4,length(p.xz));
gl_Position=VP*vec4(p,1);v=mix(ca,cb,e);v.a*=A;gl_PointSize=clamp(mix(s.x,s.y,e)*PX/gl_Position.w,1.,13.);}`;
export const MORPH_FS = DISC;

/** Blocks: lit boxes with a thin edge, faded with distance. */
export const CUBE_VS = `in vec3 p,n;in vec2 uv;in vec3 ip,is;in float ir;in vec4 ic;uniform mat4 VP;uniform float G,T;out vec3 N;out vec2 U;out vec4 C;out float D;
void main(){vec3 q=p*is*vec3(1.,1.,1.);float g=G<0.?1.:smoothstep(0.,1.,clamp(G*1.6-float(gl_InstanceID)/1200.*.6,0.,1.));q*=g;float c=cos(ir),s=sin(ir);q=vec3(c*q.x+s*q.z,q.y,-s*q.x+c*q.z);N=vec3(c*n.x+s*n.z,n.y,-s*n.x+c*n.z);U=uv;C=ic;gl_Position=VP*vec4(q+ip,1);D=gl_Position.w;}`;
export const CUBE_FS = `in vec3 N;in vec2 U;in vec4 C;in float D;uniform float F,E;out vec4 o;void main(){vec2 e=min(U,1.-U);vec2 w=fwidth(U)*1.4;float edge=1.-smoothstep(0.,1.,min(e.x/w.x,e.y/w.y));float l=.32+.5*max(0.,dot(normalize(N),normalize(vec3(.5,.9,.6))))+.12*max(0.,N.y);vec3 c=C.rgb*l*mix(.75,1.,U.y);c+=C.rgb*edge*.35;float f=clamp((D-F)/E,0.,1.);c=mix(c,vec3(.043,.043,.059),f*.88);o=vec4(mix(vec3(.043,.043,.059),c,C.a),1);}`;

/** Ribbons: segments with a width in pixels, light running along them. */
export const RIB_VS = `in vec2 q;in vec3 A,B;in vec4 c;in vec2 w;uniform mat4 VP;uniform vec2 R;uniform float T,O;out vec4 v;out vec2 k;out float f;
void main(){vec4 a=VP*vec4(A,1),b=VP*vec4(B,1);vec2 d=(b.xy/b.w-a.xy/a.w)*R;vec2 n=normalize(vec2(-d.y,d.x)+1e-6);vec4 p=mix(a,b,q.x);p.xy+=n*q.y*w.x/R*p.w;gl_Position=p;v=c;v.a*=O;k=q;f=w.y;}`;
export const RIB_FS = `in vec4 v;in vec2 k;in float f;uniform float T;out vec4 o;void main(){float a=smoothstep(1.,.2,abs(k.y));float p=f<0.?0.:pow(max(0.,1.-abs(fract(k.x-T*.35+f)-.5)*5.),2.);o=vec4(v.rgb,v.a*a*(1.+p*2.2));}`;

/** Lit balls and their glow: the anomaly, the nodes, the addresses under the pointer. */
export const BALL_VS = `in vec2 q;in vec4 b;in vec4 c;uniform mat4 VP;uniform vec3 X,Y;out vec2 k;out vec4 v;void main(){vec3 p=b.xyz+(X*q.x+Y*q.y)*b.w*(c.a>1.5?3.2:1.);k=q;v=c;gl_Position=VP*vec4(p,1);}`;
export const BALL_FS = `in vec2 k;in vec4 v;out vec4 o;void main(){float r=length(k);if(v.a>1.5){float a=exp(-r*r*5.)*.42*smoothstep(1.,.7,r);o=vec4(v.rgb*a,a);return;}if(r>1.)discard;float z=sqrt(1.-r*r);float l=.38+.72*max(0.,dot(vec3(k,z),normalize(vec3(-.45,.65,.75))));float e=smoothstep(1.,.96,r);o=vec4(v.rgb*l*e*v.a,e*v.a);}`;

/** The table simulations, moved on the graphics card. Illustrations: the real runs are replayed by the nodes. */
export const SIM_VS = NOISE + `in vec4 r;uniform mat4 VP;uniform vec4 M;uniform float T,PX,A;uniform int K;uniform vec3 C;out vec4 v;
const float PI=3.14159265,TU=6.2831853;vec3 sph(float a,float z){float s=sqrt(max(0.,1.-z*z));return vec3(s*cos(a),z,s*sin(a));}
void main(){vec3 p=vec3(0);float a=.6,s=.011,w=.5;
if(K==0){float u=fract(r.x-T*.018);float R=.1+.92*pow(u,.72);float arm=floor(r.y*4.);float j=(r.z-.5)*(r.z-.5)*(r.z-.5)*4.;float th=arm*TU/4.+j*(.35+.5*R)-2.5*log(R/.1)+T*.38;p=vec3(R*cos(th),0,R*sin(th));float eye=exp(-pow((R-.17)/.055,2.));p.y=.16-.34*R*R+eye*r.w*.34+(r.w-.5)*.09*(1.-R*.5);a=(.22+.75*eye+.45*(1.-R))*smoothstep(0.,.06,u)*smoothstep(1.,.82,u);w=.25+.75*eye;s=.010+.008*r.w;}
else if(K==1){if(r.x<.6){vec3 n=sph(r.z*TU+T*.09,r.y*2.-1.);float g=ns(n*5.+T*.12)*.65+ns(n*13.-T*.2)*.35;p=n*(.54+.012*g);a=.12+g*g*1.25;w=g*1.1;s=.012;}
 else{float id=floor(r.y*6.);float big=id<1.?1.:0.;float A0=big>.5?.75:hs(id+3.)*TU;vec3 d=normalize(vec3(cos(A0),sin(A0),(hs(id+8.)-.5)*1.1));vec3 q=normalize(cross(d,vec3(.3,.2,1.)));float sp=big>.5?.34:.17+.12*hs(id);float u=r.z;vec3 n=normalize(d+q*sp*2.*(u-.5)*1.4);float pu=big>.5?.55+.45*pow(max(0.,sin(T*.55)),2.):.5+.5*sin(T*.4+id*2.);float h=(big>.5?.6:.16+.2*hs(id+1.))*pu;p=n*(.54+h*sin(PI*u))+(vec3(hs(r.w*91.),hs(r.w*53.),hs(r.w*17.))-.5)*(.025+.05*big*sin(PI*u));a=(.35+.65*pu)*(.5+.5*pow(max(0.,1.-abs(fract(u-T*.3+r.w*.2)-.5)*3.),2.));w=.8;s=.011;}}
else if(K==2){float st=.5+.5*sin(T*.45);if(r.x<.2){vec3 n=sph(r.z*TU+T*.15,r.y*2.-1.);p=n*.2;a=.35+.5*max(0.,n.x);w=.7;s=.011;}
 else if(r.x<.68){float L=.34+floor(r.y*5.)*.17;float ph=floor(r.z*14.)/14.*TU;float th=.02+r.w*(PI-.04);float R=L*sin(th)*sin(th);p=R*vec3(sin(th)*cos(ph),cos(th),sin(th)*sin(ph));p.x*=p.x>0.?(.78-.16*st):1.55+.35*st;a=R<.2?0.:.16+.6*pow(max(0.,1.-abs(fract(r.w-T*.12+ph)-.5)*4.),2.);w=.3;s=.009;}
 else{float x=1.35-2.7*fract(r.y+T*.09*(.6+.8*r.z));float b=r.z*1.05;float rm=x<.62?.66*sqrt(max(0.,.62-.12*st-x)):0.;rm=min(rm,.85);float R=b<rm?rm+.05*b+.02*r.w:b;float an=r.w*TU*7.;p=vec3(x,R*cos(an),R*sin(an));a=(b<rm?.75:.3)*smoothstep(1.35,1.1,x)*smoothstep(-1.35,-.8,x);w=1.;s=.008;}}
else if(K==3){float fl=pow(max(0.,sin(T*.5)),1.5);vec3 sun=normalize(vec3(.85,.25,.45));if(r.x<.4){vec3 n=sph(r.z*TU+T*.07,r.y*2.-1.);float g=step(.52,ns(sph(r.z*TU,r.y*2.-1.)*2.6+3.));p=n*.56;a=(.1+.5*g)*(.35+.9*max(0.,dot(n,sun)));w=.6;s=.011;}
 else if(r.x<.74){vec3 n=sph(r.z*TU,r.y*2.-1.);float d=max(0.,dot(n,sun));p=n*(.8+.02*r.w);a=.05+pow(d,1.6)*(.12+fl*.95)*(.5+.5*ns(n*7.+T));w=.1+.4*r.w;s=.012;}
 else{float id=floor(r.y*9.);vec3 e1=sph(hs(id)*TU,hs(id+4.)*1.4-.7),e2=normalize(cross(e1,vec3(.2,1.,.3)));float u=fract(r.z+T*.05);float an=u*2.1;vec3 n=e1*cos(an)+e2*sin(an);p=n*(.57+.23*abs(sin(u*PI*4.)));float d=max(0.,dot(n,sun));a=.75*(1.-fl*smoothstep(.05,.5,d));w=1.;s=.008;}}
else if(K==4){float row=floor(r.x*34.);float x=r.y*2.-1.;float tt=x*2.2+T*.16;float y=.34*(ns(vec3(tt*1.3,row*.21,1.))-.5)+.2*(ns(vec3(tt*4.,row*.5,5.))-.5)+.07*(ns(vec3(tt*15.,row*1.7,9.))-.5);float xc=.18+.1*sin(row*.35);float dp=pow(hs(row*1.7+floor(T*.1)),3.)*.75+.12+.35*exp(-pow((row-15.)/5.,2.));float ph=smoothstep(0.,.35,fract(T*.1))*smoothstep(1.,.85,fract(T*.1));float cr=smoothstep(xc,xc+.045,x)*(1.-.45*smoothstep(xc+.05,1.,x));y+=.28-dp*cr*ph;p=vec3(x*1.05,y,(row/33.-.5)*1.7);a=.28+.65*cr*ph*dp*1.6;w=1.-cr*ph*.9;s=.010;}
else if(K==6){if(r.x<.3){vec3 q=vec3(r.y*2.-1.,.72+.16*(r.w-.5),r.z*2.-1.);float g=ns(q*2.6+vec3(T*.15,0,0));p=q*vec3(.95,1.,.95)+vec3(0,.12*(g-.5),0);a=smoothstep(.35,.8,g)*.7;w=.6;s=.02;}else{float u=fract(r.w+T*(.55+.2*hs(r.x*99.)));vec3 c=vec3(r.y*2.-1.,0,r.z*2.-1.)*.92;float g=ns(vec3(c.x*2.6+T*.15,1.9,c.z*2.6));p=vec3(c.x,.66-1.45*u,c.z);a=smoothstep(.42,.7,g)*.75;w=.35;s=.009;}}
else{float ep=floor(T*.22),pr=fract(T*.22);if(r.x<.36){float k=floor(r.y*4.);float R=.38+k*.2;float xs=(floor(r.w*5.)/4.-.5)*1.7;float an=r.z*TU;p=vec3(xs,R*cos(an),R*sin(an));if(fract(r.y*4.)>.6){an=floor(r.z*20.)/20.*TU;p=vec3((r.w-.5)*1.7,R*cos(an),R*sin(an));}a=.1;w=.2;s=.008;}
 else{float id=floor(r.y*26.);float mu=id<4.?1.:0.;float pr2=smoothstep(0.,.45,pr);float u=r.z;float side=mod(id,2.)<1.?1.:-1.;float g=mu>.5?floor(id/2.)*0.:id;float an=hs(ep*3.1+g+1.)*TU+(mu>.5&&side<0.?PI:0.);float ti=(hs(ep*1.7+g+5.)-.5)*(mu>.5?.5:1.6);float len=mu>.5?1.12:.25+.35*hs(id+ep);float R=u*len;float bd=side*u*(mu>.5?.28:1.6*hs(id*2.+ep));p=vec3(R*ti*side,R*cos(an+bd),R*sin(an+bd));a=(u<pr2?1.:0.)*(mu>.5?1.:.45)*smoothstep(1.,.75,pr);w=mu>.5?1.:.15;s=mu>.5?.015:.009;}}
p=p*M.w+M.xyz;gl_Position=VP*vec4(p,1);v=vec4(mix(C,vec3(.965,.96,.945),clamp(w,0.,1.)*.8),clamp(a,0.,1.)*A);gl_PointSize=clamp(s*M.w*PX/gl_Position.w,1.7,30.);}`;
export const SIM_FS = DISC;

/** A star and what passes in front of it. */
export const STAR_VS = `in vec2 q;out vec2 k;void main(){k=q;gl_Position=vec4(q,0,1);}`;
export const STAR_FS = NOISE + `in vec2 k;uniform vec2 R,O;uniform float T,S,Q,X,Yb,L;uniform vec3 C;out vec4 o;
float fb(vec3 p){return ns(p)*.5+ns(p*2.1)*.27+ns(p*4.3)*.15+ns(p*9.)*.08;}
void main(){vec2 p=(k*R-O)/S;float d=length(p);vec3 c=vec3(.043,.043,.059);vec3 hot=mix(C,vec3(1.),.45);
if(d<1.){float z=sqrt(1.-d*d);vec3 n=vec3(p,z);float a=T*.03;vec3 m=vec3(n.x*cos(a)+n.z*sin(a),n.y,-n.x*sin(a)+n.z*cos(a));float g=fb(m*5.+T*.04);float gg=fb(m*17.-T*.05);float limb=.38+.62*z;float sp=smoothstep(.33,.22,fb(m*2.2+4.));c=mix(C*.82,hot,g*.8+gg*.35)*limb*(1.-.45*sp)*1.12;}
float an=atan(p.y,p.x);float ray=ns(vec3(cos(an)*2.4,sin(an)*2.4,T*.06))*.6+ns(vec3(cos(an)*7.,sin(an)*7.,T*.1))*.4;float gl=exp(-(d-1.)*(3.2-1.4*ray))*.55*step(1.,d)+exp(-abs(d-1.)*26.)*.35;c+=C*gl*L;
vec2 pp=p-vec2(X,Yb);float e=length(pp);if(e<Q){float z=sqrt(max(0.,1.-e*e/(Q*Q)));float rim=pow(1.-z,3.);c=vec3(.016,.017,.024)+C*rim*.5*step(length(p),1.25);c=mix(c,vec3(.02),0.);}
c=mix(c,c/(1.+c*.18),1.);o=vec4(c,1);}`;
