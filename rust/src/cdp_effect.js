// Runs inside the existing bound Runtime object. Retain only a verifier until
// the next observation. No DOM annotations, input values or node IDs exported.
function clickAndWatch(el, owner) {
    const norm = text => (text || '').replace(/\s+/g, ' ').trim();
    const text = node => norm(node.innerText);
    const body = document.body;
    const before = text(body);
    const visible = n => n.isConnected && n.ownerDocument === document &&
        !!n.getClientRects().length && getComputedStyle(n).visibility === 'visible';
    const fields = [...body.querySelectorAll('input,textarea,select')].filter(visible);
    const safe = e => !/password|passwd|passcode|otp|captcha|验证码|密码|校验码|cvv|card|pin|one-time-code|file|hidden/i.test([e.type,e.id,e.name,e.autocomplete].join(' '));
    // Do not even sample sensitive controls. If present, withhold the proof.
    const values = fields.length <= 60 && fields.every(safe)
        ? fields.map(e => [e,e.value,e.checked]) : null;
    const watch = new MutationObserver(() => {});
    watch.observe(body, {subtree:true,childList:true,characterData:true,
        attributes:true,attributeFilter:['hidden','class','style','aria-hidden']});
    let changes;
    try { el.click(); changes = watch.takeRecords(); }
    finally { watch.disconnect(); }
    if (!values || !changes.length || changes.length > 128) return;
    // Only inspect changes made synchronously by this click. An unrelated
    // refresh between snapshots, the button itself or a toast is insufficient.
    const nodes = new Set();
    for (const change of changes) {
        if (change.type === 'childList' && change.addedNodes.length) {
            for (const n of change.addedNodes) nodes.add(n.nodeType === 1 && n instanceof HTMLElement ? n : n.parentElement);
        } else nodes.add(change.target.nodeType === 1 ? change.target : change.target.parentElement);
    }
    for (const n of nodes) {
        if (!n || n === body || n.contains(el) || el.contains(n) || !visible(n) ||
            n.closest('input,textarea,select,[contenteditable],[role=alert],[role=status],[aria-live]')) continue;
        const output = text(n);
        if (output.length < 2 || output.length > 1500 || before.includes(output) ||
            !text(body).slice(0,2500).includes(output)) continue;
        const shape = node => [...node.querySelectorAll('svg path,svg polyline,svg polygon,svg rect')]
            .slice(0,100).map(p=>[p.localName,p.getAttribute('points'),p.getAttribute('d'),
                p.getAttribute('x'),p.getAttribute('y'),p.getAttribute('width'),p.getAttribute('height')].join('|')).join(';');
        const geometry = shape(n);
        // Bounded description for the Agent. This is not an additional
        // success condition. Only a stable visible vector may be described.
        const describe = () => {
            if (!geometry) return null;
            const nodes=n.querySelectorAll('svg path,svg polyline,svg polygon,svg rect');
            if (!nodes.length || nodes.length>16) return null;
            const data=[];
            for (const p of nodes) {
                const style=getComputedStyle(p);
                if (!visible(p) || style.opacity==="0" || p.closest('defs,symbol,mask,clipPath,[hidden],[aria-hidden=true]')) return null;
                const item={shape:p.localName};
                if (p.localName==='polyline' || p.localName==='polygon'){
                    if (p.points.length<2 || p.points.length>32 || style.stroke==='none' || parseFloat(style.strokeWidth)<=0) return null;
                    const matrix=p.getScreenCTM();
                    if (!matrix) return null;
                    item.points=Array.from(p.points,point=>{
                        const q=point.matrixTransform(matrix);
                        return [Math.round(q.x*10)/10,Math.round(q.y*10)/10];
                    });
                    if (item.points.some(([x,y])=>!Number.isFinite(x+y)||x<0||x>innerWidth||y<0||y>innerHeight)) return null;
                }
                data.push(item);
            }
            return {space:"viewport_css_pixels_y_down",vectors:data};
        };
        const diagram=describe();
        const links = n.querySelectorAll('a,button,[role=link],[role=button]').length;
        owner.verifyOutput = () => {
            if (!visible(n) || !visible(el) || text(n)!==output || shape(n)!==geometry ||
                !values.every(([e,v,c])=>visible(e) && safe(e) && e.value===v && e.checked===c)) return null;
            const now=[...body.querySelectorAll('input,textarea,select')].filter(visible);
            if(now.length!==values.length || now.some((e,i)=>e!==values[i][0]))return null;
            if (JSON.stringify(describe())!==JSON.stringify(diagram)) return null;
            return {kind:geometry?'graphic':links?'controls':'text',output,geometry:diagram,unchanged_visible_fields:values.length};
        };
        return;
    }
}
