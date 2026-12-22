function(container) {
    if(location.href!==this.view.url || document.title!==this.view.title) return null;
    const lists='[role=list],[role=listbox],[role=grid],[role=table],ul,ol,table';
    const roots=Array.from(document.querySelectorAll(lists))
        .filter(e=>e.getClientRects().length && (!container||e.id===container));
    if(roots.length!==1)return null;
    const root=roots[0];
    const scope=()=>[root.id,root.tagName,root.getAttribute('aria-label'),root.dataset.filter,
        root.dataset.sort,...Array.from(root.querySelectorAll('[aria-sort]'),e=>e.getAttribute('aria-sort'))];
    const key=e=>e.dataset.id||e.dataset.key||e.id||'';
    const all=()=>Array.from(root.querySelectorAll('[role=listitem],[role=option],[role=row],li,tr'))
        .filter(e=>e.closest(lists)===root&&!e.closest('thead')&&!e.hidden&&e.getClientRects().length);
    const items=all();
    if(items.length>4096)return null;
    const ids=items.map(key);
    const box=root.getBoundingClientRect();
    const total=Number(root.getAttribute('aria-rowcount')||root.dataset.total||
        items[0]?.getAttribute('aria-setsize')||-1);
    const busy=root.getAttribute('aria-busy')==='true';
    if(busy)return {reason:'loading'};
    if(new Set(ids.filter(Boolean)).size!==ids.filter(Boolean).length)return {reason:'ambiguous_identity'};
    const full=total===items.length&&ids.every(id=>id.length>0&&id.length<=128);
    const visible=items.filter(e=>{
        const r=e.getBoundingClientRect();
        return r.bottom>Math.max(0,box.top+root.clientTop)&&r.top<Math.min(innerHeight,box.top+root.clientTop+root.clientHeight)
            &&r.right>0&&r.left<innerWidth&&getComputedStyle(e).visibility==='visible';
    });
    const rows=visible.slice(0,128).map(e=>{
        const control=this.nodes.findIndex(x=>e.contains(x.el));
        const id=key(e);
        return {key:id.length<=128?id:'',control:control<0?null:'b'+(control+1)};
    });
    const signature=()=>JSON.stringify([scope(),all().map(key),root.scrollTop]);
    const was=signature();
    this.advance=()=>{
        if(!root.isConnected||location.href!==this.view.url||document.title!==this.view.title||
            signature()!==was||root.getAttribute('aria-busy')==='true')return {ok:false,status:'target_changed'};
        const old=root.scrollTop;
        const jump=visible[Math.max(0,Math.min(126,visible.length-2))];
        const offset=jump?jump.getBoundingClientRect().top-root.getBoundingClientRect().top-root.clientTop:0;
        root.scrollTop+=offset>0?offset:Math.max(1,Math.floor(root.clientHeight*.6));
        return {ok:true,status:old===root.scrollTop?'no_progress':'ok',readback_verified:old!==root.scrollTop,background:true};
    };
    return {scope:scope(),inventory:full?ids:null,rows,
        end:root.scrollTop+root.clientHeight>=root.scrollHeight-1&&root.getAttribute('aria-busy')!=='true'};
}