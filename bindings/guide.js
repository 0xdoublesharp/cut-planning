// Render only structured values. Keep labels out of script and markup contexts.
function makeSawGuide(job, unit = '') {
  const {best, steps, pass_lower_bound: bound} = job;
  const escape = value => String(value).replace(/[&<>"']/g, c =>
    ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'}[c]));
  const suffix = unit ? ' ' + escape(unit) : '';
  const size = b => escape(b.width) + ' × ' + escape(b.height) + suffix;
  const title = part => {
    const {sheet_index:s, placement_index:i} = part;
    const name = best.solution.layouts[s].placements[i].name;
    return escape(name) + ' · row ' + (1 + Number(best.demand_indices[s][i]));
  };
  const describe = piece => {
    if (piece.part) return 'Finished · ' + title(piece.part);
    if (piece.next_pass) return 'Use in pass ' + escape(piece.next_pass);
    return piece.usable_offcut ? 'Save offcut' : 'Scrap';
  };
  const orientation = Object.assign(Object.create(null), {
    rip_fence:'Rip fence', crosscut_stop:'Crosscut sled stop', panel_stop:'Panel stop'
  });
  const fmt = x => Number(x.toFixed(3));
  function diagram(step) {
    const input = step.input.id.bounds;
    if (!Number.isFinite(input.width) || !Number.isFinite(input.height) || input.width <= 0 || input.height <= 0) {
      return '';
    }
    const rate = Math.min(588 / input.width, 183 / input.height);
    const w = fmt(rate * input.width), h = fmt(rate * input.height);
    const x = b => fmt((b.x - input.x) * rate);
    const y = b => fmt((b.y - input.y) * rate);
    const band = step.kerf_region;
    const vertical = ['left','right'].includes(step.reference_edge);
    const pieces = step.outputs.map(piece => {
      const b = piece.id.bounds;
      const pw = fmt(b.width * rate), ph = fmt(b.height * rate);
      const label = pw > 37 && ph > 21
        ? '<text x="'+fmt(x(b)+pw/2)+'" y="'+fmt(y(b)+ph/2)+'">'+escape(piece.label)+'</text>' : '';
      return '<rect x="'+x(b)+'" y="'+y(b)+'" width="'+pw+'" height="'+ph+
        '" fill="'+(piece.part?'#afe3c9':piece.next_pass?'#f2d7a8':'#e3e7ea')+'"/>'+label;
    }).join('');
    const blade = vertical
      ? 'M'+fmt(x(band)+rate*band.width/2)+' 0v'+h : 'M0 '+fmt(y(band)+rate*band.height/2)+'h'+w;
    const edge = Object.assign(Object.create(null), {
      left:'M0 0v'+h, right:'M'+w+' 0v'+h, top:'M0 0h'+w, bottom:'M0 '+h+'h'+w
    });
    const refEdge = Object.hasOwn(edge, step.reference_edge) ? edge[step.reference_edge] : '';
    const refStroke = Math.min(5, Math.max(1.5, fmt(Math.min(w, h) * 0.25)));
    return '<svg role="img" aria-label="Input piece in original sheet orientation" viewBox="-8 -8 '+(w+16)+' '+(h+16)+'">'+
      pieces+'<path d="'+blade+'" stroke="#c63920" stroke-width="'+Math.max(2,fmt(rate*(vertical?band.width:band.height)))+
      '"/><path d="'+escape(refEdge)+'" stroke="#155dc6" stroke-width="'+refStroke+'"/></svg>';
  }
  const cards = steps.map(step => {
    const id = step.input.id;
    const stock = best.solution.layouts[id.sheet_index];
    const action = step.repeat_setting ? 'Keep' : 'Set';
    const setupLabel = Object.hasOwn(orientation, step.setup.kind) ? orientation[step.setup.kind] : step.setup.kind;
    return '<article><div class="meta">Sheet '+(Number(id.sheet_index)+1)+' · '+escape(stock.sheet_name)+
      ' &nbsp; / &nbsp; Pass '+escape(step.pass)+' of '+steps.length+'</div>'+
      '<h2>Take '+escape(step.input.label)+' &nbsp; '+size(id.bounds)+'</h2>'+
      '<p>'+action+' <b>'+escape(setupLabel)+' at '+escape(step.setup.distance)+suffix+
      '</b> from the <b>'+escape(step.reference_edge)+' edge</b> of this piece.</p>'+
      (step.rotate_to == null ? '' : '<p>Orient to '+(Number(step.rotate_to)*90)+'° clockwise from the original sheet.</p>')+
      '<figure>'+diagram(step)+'<figcaption>Original sheet view &nbsp; · &nbsp; <i>Reference edge</i> &nbsp; <em>Cut</em></figcaption></figure>'+
      step.outputs.map(o => '<div class="piece"><strong>'+escape(o.label)+'</strong><span>'+size(o.id.bounds)+
        '</span><span>'+describe(o)+'</span></div>').join('')+'</article>';
  }).join('');
  const whole = best.plan.workpieces.filter(p => !p.parent && p.finished_part)
    .map(p => '<p>Sheet '+(Number(p.id.sheet_index)+1)+' · '+title(p.finished_part)+' · already finished</p>').join('');
  const count = (n, label, plural=label+'s') => Number(n)+' '+(n===1?label:plural);
  const duration = seconds => {
    if (!Number.isFinite(seconds) || seconds < 0) return '—';
    const rounded = Math.round(seconds);
    if (rounded < 60) return rounded + ' s';
    if (rounded < 3600) return Math.floor(rounded / 60) + ' min ' + (rounded % 60) + ' s';
    return Math.floor(rounded / 3600) + ' h ' + Math.floor((rounded % 3600) / 60) + ' min ' + (rounded % 60) + ' s';
  };
  const time = job.time;
  const estimate = time ? '<p><strong>Estimated time ' + duration(time.total_seconds) +
    '</strong><br>Blade travel ' + duration(time.feed_seconds) +
    ' · Setups, handling and pass overhead ' + duration(time.action_seconds) +
    ' · Sheet loading ' + duration(time.load_seconds) + '</p>' : '';
  return `<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Saw guide</title>
<style>
*{box-sizing:border-box}body{margin:0;color:#172f33;background:#f5f6f3;font:16px/1.46 system-ui,sans-serif}
main{max-width:720px;margin:auto;padding:16px}h1,h2,p,figure{margin:0 0 10px}h1{font-size:26px}
article{background:white;padding:20px;border:1px solid #d6dddf;border-radius:14px;margin:10px 0;break-inside:avoid}
.meta,figcaption{font-size:13px;color:#53636b}.meta{font-weight:650;letter-spacing:.04em}
h2{font-size:21px}figure{padding:12px;background:#f7f8fa;border-radius:9px;text-align:center}
svg{display:block;margin:auto;width:100%;height:200px}text{font:650 14px system-ui;fill:#172f33;text-anchor:middle;dominant-baseline:middle}
i,em{color:#155dc6;font-style:normal;font-weight:600}em{color:#b02a14}
nav,.piece{display:flex;align-items:center;gap:10px;flex-wrap:wrap}nav[hidden]{display:none}.piece{border-top:1px solid #ddd;padding:9px 0}
strong{min-width:3em}span:last-child{margin-left:auto;overflow-wrap:anywhere}.meta{overflow-wrap:anywhere}nav{margin:16px 0}
button{cursor:pointer;border:1px solid #b8c2c3;border-radius:8px;background:#fff;color:inherit;padding:10px 14px;font:inherit}
#next{background:#115749;border-color:#115749;color:white}button:disabled{opacity:.45;cursor:auto}
@media print{body{background:white}main{padding:0}nav{display:none}article[hidden]{display:block}article{padding:12px}svg{height:120px}}
</style><main><h1>Saw guide</h1><p>${count(best.solution.layouts.length,'sheet')} · ${count(steps.length,'pass','passes')} ·
${count(best.plan.counts.setup_changes,'setting change')}</p>
${estimate}
<p>${steps.length===bound?'Minimum passes for this layout':'Lower bound for this layout is '+escape(bound)+' passes'}</p>
${whole}<nav hidden><button id="back">Back</button><button id="next">Next pass</button><button id="all">Show all</button><button id="print">Print</button></nav>
<section aria-live="polite">${cards}</section></main>
<script>
const nav=document.querySelector('nav');if(nav)nav.hidden=false;
const cards=Array.from(document.querySelectorAll('article')), get=id=>document.getElementById(id);
let current=0,all=false;
function show(n){current=Math.max(0,Math.min(n,cards.length-1));cards.forEach((c,i)=>c.hidden=!all&&i!==current);
get('back').disabled=all||current===0;get('next').disabled=all||current>=cards.length-1;
get('all').textContent=all?'One pass':'Show all';get('all').disabled=cards.length<2}
get('back').onclick=()=>show(current-1);get('next').onclick=()=>show(current+1);
get('all').onclick=()=>{all=!all;show(current)};get('print').onclick=()=>window.print();
document.addEventListener('keydown',e=>{if(!all&&['ArrowLeft','ArrowRight'].includes(e.key))show(current+(e.key==='ArrowRight'?1:-1))});
show(0);
</script></html>`;
}
