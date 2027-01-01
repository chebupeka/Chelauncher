import { type Pen, black, ease, glint, mix, paper } from "./cel";
import { painting } from "./art";
import { themes, type Theme } from "./theme";

type Point=[number,number];

function line(p:Pen, ...points:Point[]) {
  p.beginPath();
  for (const [x,y] of points) p.lineTo(x,y);
  p.closePath();
}

function between(a:Point,b:Point,u:number):Point {
  return [mix(a[0],b[0],u),mix(a[1],b[1],u)];
}

// At the end of open space the guide lies on the long edge of a crystal.
// Its two faces catch the *same* moving sky at different angles. Passing
// the edge brings both views into register at the next vanishing point.
export function refract(p:Pen,theme:Theme,span:number,amount:number,mirror:boolean,wall:()=>void) {
  const t=ease(amount/.94);
  const xsign=mirror ? -1 : 1;
  const heading=(theme==="B" ? -.183 : -.282)-.285*t;
  const visible=ease(amount/.187);
  const join=1-ease((amount-.391)/.48);
  const full=span*1.35;
  const left:Point=[-full,0];
  const right:Point=[span*(.011+1.24*ease((amount-.04)/.855)),0];
  const altitude=span*(.132*t+.92*t*t);
  const top:Point=[span*(-.041+.355*t),-altitude];
  const bottom:Point=[span*(-.172+.074*t),altitude*.939];

  p.save();
  p.scale(xsign,1);
  p.rotate(heading);
  const reduce=join*visible;
  const border=.028+.164*join;
  const tilt=ease((amount-.27)/.55);
  // Overlap by a few logical pixels. The two clipped halves must never
  // leak an antialiased hairline of the previous sky along the joint.
  const overlap=6*ease(amount/.19);
  for (let side=0;side<2;side++) {
    const sign=side===0 ? -1 : 1;
    const point=side ? bottom : top;
    p.save();
    p.globalAlpha*=visible;
    line(p,left,point,right,[right[0],side ? 0 : overlap],[-full,side ? 0 : overlap]);
    p.clip();
    // Once the two faces fill the view, stop underpainting them.
    // Antialiasing a second black edge would leave a dark line at the join.
    if (amount<.77) {
      p.save();
      p.globalAlpha*=1-ease((amount-.67)/.10);
      p.fillStyle=black;
      p.fillRect(-full,-full,2*full,2*full);
      p.restore();
    }

    // Refraction compresses the axis across the fold. A shared vanishing
    // point prevents the star from splitting into multiple moving lights.
    p.save();
    p.transform(1+.123*join,sign*(.09+.18*tilt)*join,-sign*.43*join,
                1-(side ? .26 : .48)*join,0,0);
    p.rotate(-heading);
    p.scale(xsign,1);
    wall();
    p.restore();

    if (reduce>0) {
      // The facets reflect a slice of the old sky until it is edge-on.
      p.save();
      p.globalCompositeOperation="screen";
      p.globalAlpha*=.223*join;
      p.scale(1.28,-.85);
      p.rotate(-heading-.28+sign*.58*t);
      painting(p,themes[theme].dawn,span*1.25);
      p.restore();
      p.save();
      const cut=between(point,[0,0],.49+.12*t);
      const focus=between(side ? right : left,point,.67);
      line(p,side ? left : right,cut,point,focus);
      p.clip();
      p.scale(1.13,-.91);
      p.rotate(-heading+sign*.13);
      p.globalAlpha*=.39*join;
      wall();
      p.restore();
      const broad=p.createLinearGradient(0,0,0,sign*altitude);
      broad.addColorStop(0,side ? "#ff849fa1" : "#447fff90");
      broad.addColorStop(.21,"#14214c00");
      broad.addColorStop(.77,side ? "#5d3bad33" : "#3e44e611");
      broad.addColorStop(1,side ? "#ffa8edc2" : "#7ffafac4");
      p.globalAlpha*=join;
      p.fillStyle=broad;
      p.fillRect(-full,-full,2*full,2*full);

      const palette=side ? ["#342087","#e44387","#ff9067","#ffe7c0"] :
                           ["#241e90","#708aff","#53eaff","#e9fdff"];
      for (const [a,b] of [[left,point],[point,right]]) {
        const d=between(a,[0,0],border);
        const e=between(b,[0,0],border);
        const mid=between(a,b,.395+sign*.19*t);
        const tip=between(d,e,.78-.28*t);
        line(p,a,b,e,d);
        p.fillStyle=palette[0];
        p.fill();
        line(p,d,a,mid);
        p.fillStyle=palette[2];
        p.fill();
        line(p,mid,b,tip);
        p.fillStyle=palette[1];
        p.fill();
        line(p,mid,tip,d);
        p.fillStyle=palette[3];
        p.fill();
        p.save();
        line(p,a,b,e,d);
        p.clip();
        p.globalCompositeOperation="screen";
        p.globalAlpha*=.74;
        p.rotate(sign*(.95+1.46*t));
        painting(p,themes[theme].tunnel,span*.98);
        p.restore();
        line(p,between(a,b,.085),between(a,b,.273),between(d,e,.162));
        p.fillStyle=paper;
        p.fill();
        p.beginPath();
        p.moveTo(...a);p.lineTo(...b);
        p.strokeStyle=paper;
        p.lineWidth=3.1;
        p.stroke();
      }
    }
    p.restore();
  }
  if(reduce>0) {
    // A single continuous seam. It disappears while the two faces are
    // still visible, before the next triangular aperture is in sight.
    p.globalAlpha*=reduce;
    const stripe=p.createLinearGradient(0,-22,0,23);
    stripe.addColorStop(0,"#56eaff00");
    stripe.addColorStop(.24,"#72acffba");
    stripe.addColorStop(.44,"#c0f7ff");
    stripe.addColorStop(.52,"#fff4cb");
    stripe.addColorStop(.66,"#ff6551b9");
    stripe.addColorStop(.81,"#f843be59");
    stripe.addColorStop(1,"#e149dc00");
    line(p,left,[0,-23*reduce],right,[0,23*reduce]);
    p.fillStyle=stripe;
    p.fill();
    line(p,left,[0,-3*reduce],right,[0,2*reduce]);
    p.fillStyle=paper;
    p.fill();
    glint(p,0,0,29*reduce,paper);
  }
  p.restore();
}
